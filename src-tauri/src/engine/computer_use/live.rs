//! A session with a live model that stays open for the whole task. It is shown the screen as soon as that has come to
//! rest, answers with calls of one function, `act`, and hears at once that they were taken: what they did it sees in
//! the next picture.

use super::transport::{Address, Dialect, Line, Out};
use crate::llm::provider::{StreamUsage, ThinkingLevel};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

/// Said to a live model on top of what every model is told.
const BY_CALLING: &str = "\n\n你在一条实时连接上：屏幕一变就会收到新画面，只看最新的一张。每次都调用 act 函数来回答，参数就是上面的 JSON 对象，不要说话。act 立刻返回只表示动作已经发出，做成了没有看下一张画面。";

/// Marks the messages a question does not work without.
const NEEDED: &str = "needed";

/// Where the microphone goes while a live session is up.
static EAR: Mutex<Option<UnboundedSender<Out>>> = Mutex::new(None);

/// Passes on what the user says, 16 kHz.
pub fn hear(samples: &[f32]) {
    let mut ear = EAR.lock().unwrap();
    if ear.as_ref().is_some_and(|to| to.send(Out::Sound(samples.to_vec())).is_err()) {
        *ear = None;
    }
}

pub struct Live {
    dialect: Dialect,
    line: Line,
    /// Which question it is at. Answers to an earlier one are not for us any more.
    turn: u64,
    /// The question it is still answering.
    open: bool,
    /// The picture it was shown last.
    shown: Option<u64>,
    /// What an old round left in the conversation. It goes with the next one, so that the session does not fill up.
    spent: Vec<String>,
    /// The other side said that it is about to hang up.
    leaving: bool,
    /// Whether it can be told to keep a receipt to itself.
    quiet: bool,
}

pub struct Answer {
    /// The arguments of `act`, as they were written.
    pub plan: String,
    pub usage: Option<StreamUsage>,
}

pub enum Trouble {
    /// The connection is gone; a new one may do.
    Lost(String),
    Refused(String),
}

/// The function a live model acts with.
fn act_function() -> Value {
    const ACTIONS: [&str; 14] =
        ["open", "url", "focus", "click", "type", "key", "scroll", "drag", "wait", "zoom", "mark", "unmark", "done", "ask"];
    const FIELDS: [(&str, &str, &str); 26] = [
        ("el", "number", "控件编号"),
        ("x", "number", "0–1000"),
        ("y", "number", "0–1000"),
        ("w", "number", "0–1000"),
        ("h", "number", "0–1000"),
        ("from_x", "number", "拖动起点"),
        ("from_y", "number", "拖动起点"),
        ("to_x", "number", "拖动终点"),
        ("to_y", "number", "拖动终点"),
        ("text", "string", "要输入或标注的字"),
        ("clear", "boolean", "先清空"),
        ("enter", "boolean", "最后回车"),
        ("double", "boolean", "双击"),
        ("button", "string", "right 是右键"),
        ("direction", "string", "up、down、left、right"),
        ("amount", "number", "滚几格"),
        ("name", "string", "应用名"),
        ("url", "string", "网址"),
        ("title", "string", "窗口标题里的字"),
        ("ms", "number", "等多久"),
        ("shape", "string", "批注的样子"),
        ("color", "string", "批注的颜色"),
        ("id", "string", "批注的名字"),
        ("count", "number", "计分牌的数"),
        ("summary", "string", "答案"),
        ("question", "string", "要问用户的话"),
    ];
    let mut fields: serde_json::Map<String, Value> =
        FIELDS.iter().map(|(name, kind, about)| (name.to_string(), json!({ "type": kind, "description": about }))).collect();
    fields.insert("action".into(), json!({ "type": "string", "enum": ACTIONS }));
    fields.insert("keys".into(), json!({ "type": "array", "items": { "type": "string" } }));
    fields.insert("points".into(), json!({ "type": "array", "items": { "type": "array", "items": { "type": "number" } } }));
    let action = json!({ "type": "object", "properties": fields, "required": ["action"] });
    json!({
        "name": "act",
        "description": "按顺序执行一串动作",
        "parameters": {
            "type": "object",
            "properties": {
                "say": { "type": "string", "description": "眼下这一步在做什么，20 字以内" },
                "do": { "type": "array", "items": action },
            },
            "required": ["say", "do"],
        },
    })
}

/// How a session of this kind is set up: `thinking` as little as the model takes.
pub fn setup(to: &Address, system: &str, thinking: Option<ThinkingLevel>) -> Value {
    let told = format!("{system}{BY_CALLING}");
    let mut function = act_function();
    match to.dialect {
        Dialect::OpenAi => {
            function["type"] = "function".into();
            let mut session = json!({
                "type": "realtime",
                "model": to.model,
                "instructions": told,
                "output_modalities": ["text"],
                "tools": [function],
                "tool_choice": "required",
                "audio": { "input": {
                    "format": { "type": "audio/pcm", "rate": 24000 },
                    // What was said becomes part of the conversation; when to answer is up to us.
                    "turn_detection": { "type": "server_vad", "silence_duration_ms": 300, "create_response": false, "interrupt_response": true },
                } },
            });
            if let Some(level) = thinking {
                session["reasoning"] = json!({ "effort": level.effort() });
            }
            session
        }
        Dialect::Gemini => {
            if !waits_for_answers(&to.model) {
                function["behavior"] = "NON_BLOCKING".into();
            }
            json!({ "setup": {
                "model": format!("models/{}", to.model.trim_start_matches("models/")),
                "generationConfig": { "responseModalities": ["AUDIO"], "mediaResolution": "MEDIA_RESOLUTION_HIGH" },
                "systemInstruction": { "parts": [{ "text": told }] },
                "tools": [{ "functionDeclarations": [function] }],
                // Sessions with pictures end after two minutes unless old ones may be dropped.
                "contextWindowCompression": { "slidingWindow": {} },
            } })
        }
    }
}

/// The one Gemini Live model that knows only calls it waits for.
fn waits_for_answers(model: &str) -> bool {
    model.contains("gemini-3.1")
}

fn read(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_default()
}

impl Drop for Live {
    fn drop(&mut self) {
        // The line closes once nobody can send on it any more.
        EAR.lock().unwrap().take_if(|to| to.same_channel(&self.line.out));
    }
}

impl Live {
    /// Sets the session up over a connection that was just opened.
    pub async fn start(to: &Address, mut line: Line, session: Value) -> Result<Self, String> {
        const PATIENCE: Duration = Duration::from_secs(10);
        let ready = async {
            // WebRTC brought its session along when it called.
            let first = match to.dialect {
                Dialect::OpenAi if line.name == "WebRTC" => None,
                Dialect::OpenAi => Some(json!({ "type": "session.update", "session": session })),
                Dialect::Gemini => Some(session),
            };
            let waits = first.is_some();
            if let Some(first) = first {
                let _ = line.out.send(Out::Say(first.to_string()));
            }
            while let Some(raw) = line.heard.recv().await {
                let v = read(&raw);
                match v["type"].as_str() {
                    Some("session.updated") => return Ok(()),
                    Some("session.created") if !waits => return Ok(()),
                    Some("error") => return Err(told(&v["error"]["message"])),
                    _ if v.get("setupComplete").is_some() => return Ok(()),
                    _ if v["closed"].is_string() => return Err(told(&v["closed"])),
                    _ => {}
                }
            }
            Err("实时接口一接通就断开了".to_string())
        };
        tokio::time::timeout(PATIENCE, ready).await.map_err(|_| "实时接口没有回应".to_string())??;
        *EAR.lock().unwrap() = Some(line.out.clone());
        Ok(Self { dialect: to.dialect, line, turn: 0, open: false, shown: None, spent: Vec::new(), leaving: false, quiet: !waits_for_answers(&to.model) })
    }

    pub fn name(&self) -> &'static str {
        self.line.name
    }

    /// How large a picture may be to fit into a message.
    pub fn room(&self) -> usize {
        self.line.room.saturating_sub(2048) * 3 / 4
    }

    /// Whether it can take another question.
    pub fn is_up(&self) -> bool {
        !self.leaving && !self.line.out.is_closed() && !self.line.heard.is_closed()
    }

    fn say(&self, v: &Value) {
        let _ = self.line.out.send(Out::Say(v.to_string()));
    }

    /// Sends the screen ahead, while the rest of the question is still being put together.
    pub fn show(&mut self, jpeg: &[u8], id: u64) {
        if self.shown == Some(id) {
            return;
        }
        let data = B64.encode(jpeg);
        let message = match self.dialect {
            Dialect::OpenAi => {
                let item = format!("pic_{id}");
                let message = json!({ "type": "conversation.item.create", "event_id": NEEDED, "item": {
                    "id": item, "type": "message", "role": "user",
                    "content": [{ "type": "input_image", "image_url": format!("data:image/jpeg;base64,{data}") }],
                } });
                self.spent.extend(self.shown.map(|old| format!("pic_{old}")));
                message
            }
            Dialect::Gemini => json!({ "realtimeInput": { "video": { "data": data, "mimeType": "image/jpeg" } } }),
        };
        self.shown = Some(id);
        let _ = self.line.out.send(Out::Picture(message.to_string()));
    }

    /// Asks for the next actions. `written` gets the plan piece by piece, `interrupted` hears the user start to talk.
    pub async fn ask(&mut self, text: &str, mut written: impl FnMut(&str), interrupted: impl Fn()) -> Result<Answer, Trouble> {
        const SILENCE: Duration = Duration::from_secs(45);
        self.turn += 1;
        match self.dialect {
            Dialect::OpenAi => {
                if self.open {
                    self.say(&json!({ "type": "response.cancel", "event_id": "aside" }));
                }
                for item in std::mem::take(&mut self.spent) {
                    self.say(&json!({ "type": "conversation.item.delete", "event_id": "aside", "item_id": item }));
                }
                let item = format!("ask_{}", self.turn);
                self.say(&json!({ "type": "conversation.item.create", "event_id": NEEDED, "item": {
                    "id": item, "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }],
                } }));
                self.spent.push(item);
                self.say(&json!({ "type": "response.create", "event_id": NEEDED, "response": { "metadata": { "turn": self.turn.to_string() } } }));
            }
            Dialect::Gemini => self.say(&json!({ "realtimeInput": { "text": text } })),
        }
        self.open = true;
        let mut reading = Reading::default();
        loop {
            let raw = match tokio::time::timeout(SILENCE, self.line.heard.recv()).await {
                Ok(Some(raw)) => raw,
                Ok(None) => return Err(Trouble::Lost("实时连接断开了".into())),
                Err(_) => return Err(Trouble::Lost("模型太久没有回应".into())),
            };
            let v = read(&raw);
            let answer = match self.dialect {
                Dialect::OpenAi => self.read_openai(&v, &mut reading, &mut written, &interrupted),
                Dialect::Gemini => self.read_gemini(&v, &mut reading),
            };
            if let Some(answer) = answer {
                self.open = false;
                return answer;
            }
        }
    }

    fn read_openai(&mut self, v: &Value, reading: &mut Reading, written: &mut impl FnMut(&str), interrupted: &impl Fn()) -> Option<Result<Answer, Trouble>> {
        let ours = |id: &Value| reading.response.as_deref().is_some_and(|r| id == r);
        match v["type"].as_str()? {
            "response.created" if v["response"]["metadata"]["turn"] == self.turn.to_string() => {
                reading.response = v["response"]["id"].as_str().map(str::to_string);
            }
            "response.function_call_arguments.delta" if ours(&v["response_id"]) => {
                // Of two calls in one answer the first is done; the next look decides about the rest.
                let call = v["item_id"].as_str().unwrap_or_default();
                if reading.call.get_or_insert_with(|| call.to_string()) == call {
                    written(v["delta"].as_str().unwrap_or_default());
                }
            }
            "response.done" if ours(&v["response"]["id"]) => {
                let response = &v["response"];
                let mut plan = None;
                for item in response["output"].as_array().into_iter().flatten() {
                    self.spent.extend(item["id"].as_str().map(str::to_string));
                    if item["type"] != "function_call" {
                        continue;
                    }
                    // Taken: the call is answered before anything was done.
                    let receipt = format!("ok_{}_{}", self.turn, self.spent.len());
                    self.say(&json!({ "type": "conversation.item.create", "event_id": "aside", "item": {
                        "id": receipt, "type": "function_call_output", "call_id": item["call_id"], "output": "{\"dispatched\":true}",
                    } }));
                    self.spent.push(receipt);
                    plan = plan.or_else(|| item["arguments"].as_str().map(str::to_string));
                }
                if response["status"] == "failed" {
                    return Some(Err(Trouble::Refused(told(&response["status_details"]["error"]["message"]))));
                }
                let used = &response["usage"];
                let usage = used.is_object().then(|| StreamUsage {
                    input_tokens: used["input_tokens"].as_u64().unwrap_or(0),
                    output_tokens: used["output_tokens"].as_u64().unwrap_or(0),
                    cached_tokens: used["input_token_details"]["cached_tokens"].as_u64().unwrap_or(0),
                    ..Default::default()
                });
                return Some(Ok(Answer { plan: plan.unwrap_or_default(), usage }));
            }
            "input_audio_buffer.speech_started" => interrupted(),
            // An answer that was over before it could be cancelled, or a picture that was never sent, is nothing to tell.
            "error" if v["error"]["event_id"] != "aside" => {
                return Some(Err(Trouble::Refused(told(&v["error"]["message"]))));
            }
            _ => {}
        }
        None
    }

    fn read_gemini(&mut self, v: &Value, reading: &mut Reading) -> Option<Result<Answer, Trouble>> {
        if let Some(why) = v["closed"].as_str() {
            return Some(Err(Trouble::Refused(why.to_string())));
        }
        if v.get("goAway").is_some() {
            self.leaving = true;
        }
        let used = &v["usageMetadata"];
        if used.is_object() {
            let thoughts = used["thoughtsTokenCount"].as_u64().unwrap_or(0);
            reading.usage = Some(StreamUsage {
                input_tokens: used["promptTokenCount"].as_u64().unwrap_or(0),
                output_tokens: used["responseTokenCount"].as_u64().unwrap_or(0) + thoughts,
                cached_tokens: used["cachedContentTokenCount"].as_u64().unwrap_or(0),
                reasoning_tokens: thoughts,
                ..Default::default()
            });
        }
        if v["serverContent"]["interrupted"] == true {
            // That was the answer to the question before this one.
            reading.plan = None;
        }
        for call in v["toolCall"]["functionCalls"].as_array().into_iter().flatten() {
            let mut receipt = json!({ "id": call["id"], "name": call["name"], "response": { "result": "dispatched" } });
            if self.quiet {
                receipt["scheduling"] = "SILENT".into();
            }
            self.say(&json!({ "toolResponse": { "functionResponses": [receipt] } }));
            if reading.plan.is_none() {
                reading.plan = Some(call["args"].to_string());
            }
        }
        let over = v["serverContent"]["turnComplete"] == true;
        if reading.plan.is_some() || (over && v["serverContent"]["interrupted"] != true) {
            return Some(Ok(Answer { plan: reading.plan.take().unwrap_or_default(), usage: reading.usage.take() }));
        }
        None
    }
}

/// What came of an answer so far.
#[derive(Default)]
struct Reading {
    response: Option<String>,
    call: Option<String>,
    plan: Option<String>,
    usage: Option<StreamUsage>,
}

fn told(v: &Value) -> String {
    v.as_str().filter(|s| !s.is_empty()).unwrap_or("实时接口没有说明原因").to_string()
}

#[cfg(test)]
mod tests {
    use super::super::transport::dial_websocket;
    use super::*;
    use crate::engine::computer_use::protocol::{ActionPrimitive, Heard, PlanReader, Sight};
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    type Served = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

    /// A live API on this computer, played by `script`.
    async fn serve<F>(dialect: Dialect, model: &str, script: impl FnOnce(Served) -> F + Send + 'static) -> Address
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", port.local_addr().unwrap());
        tokio::spawn(async move {
            let (stream, _) = port.accept().await.unwrap();
            script(tokio_tungstenite::accept_async(stream).await.unwrap()).await;
        });
        // The time a request may take says nothing about how long the connection stays.
        let client = reqwest::Client::builder().timeout(Duration::from_millis(700)).build().unwrap();
        Address { client, dialect, base_url, key: "k".into(), model: model.into() }
    }

    async fn hear(ws: &mut Served) -> Value {
        loop {
            if let Message::Text(text) = ws.next().await.unwrap().unwrap() {
                return read(&text);
            }
        }
    }

    async fn say(ws: &mut Served, v: Value) {
        ws.send(Message::text(v.to_string())).await.unwrap();
    }

    fn sight() -> Sight {
        Sight { area: (0, 0, 2000, 1000), elements: Vec::new(), listed: 0 }
    }

    #[tokio::test]
    async fn a_realtime_answer_is_acted_on_while_it_is_written() {
        let to = serve(Dialect::OpenAi, "gpt-realtime-2.1", |mut ws| async move {
            let update = hear(&mut ws).await;
            assert_eq!(update["session"]["reasoning"]["effort"], "minimal");
            assert_eq!(update["session"]["audio"]["input"]["turn_detection"]["create_response"], false);
            say(&mut ws, json!({ "type": "session.updated" })).await;
            let picture = hear(&mut ws).await;
            assert!(picture["item"]["content"][0]["image_url"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
            assert_eq!(hear(&mut ws).await["item"]["content"][0]["text"], "第一问");
            assert_eq!(hear(&mut ws).await["response"]["metadata"]["turn"], "1");
            tokio::time::sleep(Duration::from_millis(900)).await;
            say(&mut ws, json!({ "type": "response.created", "response": { "id": "r1", "metadata": { "turn": "1" } } })).await;
            for piece in [r#"{"say":"点一下","do":[{"action":"click","x":500,"#, r#""y":250}"#] {
                say(&mut ws, json!({ "type": "response.function_call_arguments.delta", "response_id": "r1", "item_id": "c1", "delta": piece })).await;
            }
            // The user talks into it, and the next question comes while this answer is still open.
            say(&mut ws, json!({ "type": "input_audio_buffer.speech_started" })).await;
            assert_eq!(hear(&mut ws).await["type"], "response.cancel");
            assert_eq!(hear(&mut ws).await["item_id"], "ask_1");
            assert_eq!(hear(&mut ws).await["item"]["content"][0]["text"], "第二问");
            hear(&mut ws).await;
            say(&mut ws, json!({ "type": "response.done", "response": { "id": "r1", "status": "cancelled", "output": [] } })).await;
            say(&mut ws, json!({ "type": "error", "error": { "event_id": "aside", "message": "nothing to cancel" } })).await;
            say(&mut ws, json!({ "type": "response.created", "response": { "id": "r2", "metadata": { "turn": "2" } } })).await;
            let done = r#"{"say":"","do":[{"action":"done"}]}"#;
            say(&mut ws, json!({ "type": "response.done", "response": {
                "id": "r2", "status": "completed",
                "output": [{ "id": "c2", "type": "function_call", "call_id": "call_2", "arguments": done }],
                "usage": { "input_tokens": 900, "output_tokens": 12, "input_token_details": { "cached_tokens": 600 } },
            } })).await;
            let receipt = hear(&mut ws).await;
            assert_eq!((&receipt["item"]["type"], &receipt["item"]["call_id"]), (&json!("function_call_output"), &json!("call_2")));
            assert!(ws.next().await.is_none_or(|m| matches!(m, Ok(Message::Close(_)) | Err(_))));
        })
        .await;
        let session = setup(&to, "规则", Some(ThinkingLevel::Minimal));
        let mut live = Live::start(&to, dial_websocket(&to).await.unwrap(), session).await.unwrap();
        live.show(&[1, 2, 3], 7);
        live.show(&[1, 2, 3], 7);
        let (tx, mut acted) = tokio::sync::mpsc::unbounded_channel();
        let (sight, mut reader) = (sight(), PlanReader::default());
        let talked = tokio::sync::Notify::new();
        {
            let first = live.ask(
                "第一问",
                |more| reader.read(more, &sight).into_iter().for_each(|h| drop(tx.send(h))),
                || talked.notify_one(),
            );
            tokio::select! {
                _ = first => panic!("还没有写完"),
                _ = talked.notified() => {}
            }
        }
        assert_eq!(acted.recv().await, Some(Heard::Say("点一下".into())));
        let Some(Heard::Do(step)) = acted.recv().await else { panic!() };
        assert_eq!(step.action, ActionPrimitive::Click { x: 1000, y: 250, button: "left".into() });
        let Ok(answer) = live.ask("第二问", |_| {}, || {}).await else { panic!() };
        assert!(answer.plan.contains("done"));
        assert_eq!(answer.usage.unwrap().cached_tokens, 600);
        assert!(live.is_up());
    }

    #[tokio::test]
    async fn gemini_live_is_shown_the_screen_and_answers_with_a_call() {
        let to = serve(Dialect::Gemini, "gemini-live-1", |mut ws| async move {
            let setup = &hear(&mut ws).await["setup"];
            assert_eq!(setup["model"], "models/gemini-live-1");
            assert_eq!(setup["tools"][0]["functionDeclarations"][0]["behavior"], "NON_BLOCKING");
            ws.send(Message::binary(r#"{"setupComplete":{}}"#)).await.unwrap();
            assert_eq!(hear(&mut ws).await["realtimeInput"]["video"]["mimeType"], "image/jpeg");
            assert_eq!(hear(&mut ws).await["realtimeInput"]["text"], "看");
            say(&mut ws, json!({ "serverContent": { "interrupted": true, "turnComplete": true } })).await;
            say(&mut ws, json!({ "goAway": { "timeLeft": "10s" } })).await;
            say(&mut ws, json!({
                "toolCall": { "functionCalls": [{ "id": "f1", "name": "act", "args": { "say": "好", "do": [{ "action": "done" }] } }] },
                "usageMetadata": { "promptTokenCount": 300, "responseTokenCount": 20 },
            })).await;
            assert_eq!(hear(&mut ws).await["toolResponse"]["functionResponses"][0]["scheduling"], "SILENT");
        })
        .await;
        let session = setup(&to, "规则", None);
        let mut live = Live::start(&to, dial_websocket(&to).await.unwrap(), session).await.unwrap();
        live.show(&[1], 1);
        let Ok(answer) = live.ask("看", |_| {}, || {}).await else { panic!() };
        assert_eq!(read(&answer.plan)["do"][0]["action"], "done");
        assert_eq!(answer.usage.unwrap().input_tokens, 300);
        assert!(!live.is_up());
    }

    #[tokio::test]
    async fn a_session_that_is_turned_down_says_why() {
        let to = serve(Dialect::OpenAi, "gpt-realtime", |mut ws| async move {
            hear(&mut ws).await;
            say(&mut ws, json!({ "type": "error", "error": { "message": "Unknown parameter: 'session.reasoning'." } })).await;
        })
        .await;
        let session = setup(&to, "", Some(ThinkingLevel::Minimal));
        let line = dial_websocket(&to).await.unwrap();
        assert!(Live::start(&to, line, session).await.err().unwrap().contains("reasoning"));
    }
}
