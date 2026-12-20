import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import {
  CheckIcon,
  ChevronRightIcon,
  CloseIcon,
  DockIcon,
  EyeIcon,
  EyeOffIcon,
  ModeIcon,
  ScanIcon,
  SettingsIcon,
} from "../shared/icons";
import { MorphOrb } from "../shared/AgentCloud";
import { ISLAND_PAD, VoiceIsland } from "./VoiceIsland";
import { useVoice } from "../shared/useVoice";
import type { AgentStatus, AppMode, LogicalRect, StateSnapshot } from "../shared/types";

const MODE_LABEL: Record<AppMode, string> = {
  NormalScan: "正常扫描",
  ManualOnly: "仅手动召唤",
  PrivacyClosed: "彻底闭眼",
};

const NEXT_MODE: Record<AppMode, AppMode> = {
  NormalScan: "ManualOnly",
  ManualOnly: "PrivacyClosed",
  PrivacyClosed: "NormalScan",
};

// Window is anchored to the work-area bottom-left by Rust, so the orb keeps the same
// screen position no matter how large the window grows around it.
const ORB = 34;
const MARGIN = 12;
const ORB_CENTER_X = MARGIN + ORB / 2;
const ACTION = 30;
const ARC_RADIUS = 62;
const ARC_ANGLES = [96, 64, 32, 0];
const SIDE_LEFT = MARGIN + ORB + 8;

const REST_SIZE: [number, number] = [84, 88];
// Extra width leaves room for labels that extend outward past the rightmost action.
const ARC_SIZE: [number, number] = [230, 150];
const MENU_SIZE: [number, number] = [220, 250];
const SIDE_WIDTH = 320;
const DOCK_SIZE: [number, number] = [14, 72];

type ArcStage = "rest" | "opening" | "open" | "closing";
type OrbMood = "idle" | "scan" | "unread" | "chat" | "listen" | "transcribe" | "closed" | "sleep";

interface Layout {
  w: number;
  h: number;
  rects: LogicalRect[];
}

function fullRect(w: number, h: number): LogicalRect[] {
  return [{ x: 0, y: 0, width: w, height: h }];
}

function orbRect(w: number, h: number, isRight: boolean, isTop: boolean): LogicalRect[] {
  return [
    {
      x: isRight ? w - MARGIN - ORB - 4 : MARGIN - 4,
      y: isTop ? MARGIN - 4 : h - MARGIN - ORB - 4,
      width: ORB + 8,
      height: ORB + 8,
    },
  ];
}

const ARC_ANGLES_RIGHT = [96, 128, 160, 180];

function arcPoint(idx: number, w: number, h: number, isRight: boolean, isTop: boolean) {
  const angle = isRight ? ARC_ANGLES_RIGHT[idx] : ARC_ANGLES[idx];
  const rad = (angle * Math.PI) / 180;
  const cx = isRight ? w - MARGIN - ORB / 2 : ORB_CENTER_X;
  const cy = isTop ? MARGIN + ORB / 2 : h - MARGIN - ORB / 2;
  const dySign = isTop ? 1 : -1;
  return {
    x: cx + ARC_RADIUS * Math.cos(rad),
    y: cy + dySign * ARC_RADIUS * Math.sin(rad),
    dx: -ARC_RADIUS * Math.cos(rad),
    dy: -dySign * ARC_RADIUS * Math.sin(rad),
  };
}

// Label sits just beyond the action, pushed outward along the same ray so it never covers a neighbour.
function tipPlacement(idx: number, w: number, h: number, isRight: boolean, isTop: boolean): { left: number; top: number; transform: string } {
  const angle = isRight ? ARC_ANGLES_RIGHT[idx] : ARC_ANGLES[idx];
  const rad = (angle * Math.PI) / 180;
  const r = ARC_RADIUS + ACTION / 2 + 6;
  const cx = isRight ? w - MARGIN - ORB / 2 : ORB_CENTER_X;
  const cy = isTop ? MARGIN + ORB / 2 : h - MARGIN - ORB / 2;
  const left = cx + r * Math.cos(rad);
  const top = cy + (isTop ? 1 : -1) * r * Math.sin(rad);
  const vShift = isTop ? "0%" : "-100%";
  if (isRight) {
    if (angle <= 100) return { left, top, transform: `translate(-50%, ${vShift})` };
    if (angle >= 170) return { left, top, transform: "translate(-100%, -50%)" };
    return { left, top, transform: `translate(-100%, ${isTop ? "-30%" : "-70%"})` };
  }
  if (angle >= 80) return { left, top, transform: `translate(-50%, ${vShift})` };
  if (angle <= 10) return { left, top, transform: "translate(0, -50%)" };
  return { left, top, transform: `translate(0, ${isTop ? "-30%" : "-70%"})` };
}

function moodOf(snap: StateSnapshot): OrbMood {
  switch (snap.visual_state) {
    case "Scanning":
      return "scan";
    case "UnreadResult":
      return "unread";
    case "Chatting":
      return "chat";
    case "Listening":
      return "listen";
    case "Transcribing":
      return "transcribe";
    case "PrivacyClosed":
      return "closed";
    case "Sleep":
      return "sleep";
    default:
      return "idle";
  }
}

function Orb({
  mood,
  dragOver,
  badge,
  agent,
}: {
  mood: OrbMood;
  dragOver: boolean;
  badge: number | "dot" | null;
  agent: AgentStatus | null;
}) {
  const isListen = mood === "listen";
  const cloudState = agent === null ? null : agent === "Running" ? "run" : agent === "WaitingApproval" ? "wait" : "idle";
  return (
    <MorphOrb
      agent={isListen ? null : cloudState}
      mood={mood}
      dragOver={dragOver}
      eyesClosed={mood === "closed" || mood === "sleep"}
      eyesLook={mood === "scan"}
      voiceWave={isListen}
      before={
        (mood === "scan" || mood === "transcribe" || dragOver) &&
        !isListen &&
        cloudState === null && (
          <svg className="orb-ring" viewBox="0 0 46 46" aria-hidden="true">
            <circle cx="23" cy="23" r="21" />
          </svg>
        )
      }
      after={
        badge !== null && (
          <span className="orb-badge font-mono-num" data-dot={badge === "dot"}>
            {badge === "dot" ? null : badge > 9 ? "9+" : badge}
          </span>
        )
      }
    />
  );
}

export function CapsuleApp() {
  const [snap, setSnap] = useState<StateSnapshot | null>(null);
  const [altPassthrough, setAltPassthrough] = useState(false);
  const [arcStage, setArcStage] = useState<ArcStage>("rest");
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [dockPeek, setDockPeek] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [island, setIsland] = useState<{ w: number; h: number } | null>(null);
  const [localAnchor, setLocalAnchor] = useState<string>("bottom-left");
  const [dragging, setDragging] = useState(false);
  const voice = useVoice();
  const orbAnchor = snap?.orb_anchor || localAnchor;
  const orbEdgePos = snap?.orb_edge_pos ?? null;

  const lastLayoutRef = useRef<string>("");
  const hoverTimerRef = useRef<number | null>(null);
  const leaveTimerRef = useRef<number | null>(null);
  const closeAnimTimerRef = useRef<number | null>(null);
  const rafRef = useRef<number | null>(null);
  const clickTimerRef = useRef<number | null>(null);
  const dragRef = useRef<{
    pointerId: number;
    startScreenX: number;
    startScreenY: number;
    offsetX: number;
    offsetY: number;
    dragging: boolean;
    lastX: number;
    lastY: number;
  } | null>(null);
  const dragMovedRef = useRef(false);
  const dragInFlightRef = useRef(false);
  const dragPendingRef = useRef<{ tx: number; ty: number; gx: number; gy: number } | null>(null);

  useEffect(() => {
    api.getState().then(setSnap).catch(() => {});
    api
      .getVoiceStatus()
      .then((v) => {
        if (v.config.orb_anchor) setLocalAnchor(v.config.orb_anchor);
      })
      .catch(() => {});
    const unState = api.onState(setSnap);
    const unAlt = api.onAltPassthrough(setAltPassthrough);
    return () => {
      unState.then((fn) => fn());
      unAlt.then((fn) => fn());
    };
  }, []);

  const displayPhrase = dragOver ? "松手投喂给 Glimpse" : snap?.hook_phrase ?? null;
  const approval = snap?.pending_approval ?? null;
  const arcActive = arcStage !== "rest";
  const voiceOn = island !== null;
  const hasSide = Boolean(displayPhrase || approval) && !voiceOn;
  const hidden = !snap || snap.stealth_hidden || Boolean(snap.auto_stealth_reason) || snap.game_suppressed;

  const isRight =
    orbAnchor === "right" ||
    orbAnchor === "bottom-right" ||
    orbAnchor === "top-right" ||
    ((orbAnchor === "top" || orbAnchor === "bottom") && (orbEdgePos ?? 0) > 0.55);
  const isTop =
    orbAnchor === "top" ||
    orbAnchor === "top-left" ||
    orbAnchor === "top-right" ||
    ((orbAnchor === "left" || orbAnchor === "right") && (orbEdgePos ?? 1) < 0.45);

  const computeLayout = useCallback((): Layout | null => {
    if (!snap || hidden) return null;
    if (island) {
      const edge = MARGIN - ISLAND_PAD;
      const w = Math.max(REST_SIZE[0], island.w + edge + 8);
      const h = Math.max(REST_SIZE[1], island.h + edge + 8);
      return { w, h, rects: fullRect(w, h) };
    }
    if (snap.docked && !dockPeek) {
      return { w: DOCK_SIZE[0], h: DOCK_SIZE[1], rects: fullRect(DOCK_SIZE[0], DOCK_SIZE[1]) };
    }
    if (menuOpen) {
      return { w: MENU_SIZE[0], h: MENU_SIZE[1], rects: fullRect(MENU_SIZE[0], MENU_SIZE[1]) };
    }
    if (hasSide) {
      const h = displayPhrase && approval ? 132 : REST_SIZE[1];
      return { w: SIDE_WIDTH, h, rects: fullRect(SIDE_WIDTH, h) };
    }
    if (arcActive) {
      return { w: ARC_SIZE[0], h: ARC_SIZE[1], rects: fullRect(ARC_SIZE[0], ARC_SIZE[1]) };
    }
    return { w: REST_SIZE[0], h: REST_SIZE[1], rects: orbRect(REST_SIZE[0], REST_SIZE[1], isRight, isTop) };
  }, [snap, hidden, island, dockPeek, menuOpen, hasSide, displayPhrase, approval, arcActive, isRight, isTop]);

  useLayoutEffect(() => {
    const layout = computeLayout();
    if (!layout) return;
    const key = JSON.stringify(layout);
    if (key === lastLayoutRef.current) return;
    lastLayoutRef.current = key;
    api.setCapsuleWindowSize(layout.w, layout.h, layout.rects).catch(() => {});
    api.updateCapsuleHitRects(layout.rects).catch(() => {});
  }, [computeLayout]);

  const clearTimers = () => {
    for (const ref of [hoverTimerRef, leaveTimerRef, closeAnimTimerRef]) {
      if (ref.current) {
        window.clearTimeout(ref.current);
        ref.current = null;
      }
    }
    if (rafRef.current) {
      window.cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
  };

  const beginArcOpen = () => {
    if (closeAnimTimerRef.current) {
      window.clearTimeout(closeAnimTimerRef.current);
      closeAnimTimerRef.current = null;
    }
    setArcStage("opening");
    if (rafRef.current) window.cancelAnimationFrame(rafRef.current);
    // Two frames: let the window grow first, then fan the actions out.
    rafRef.current = window.requestAnimationFrame(() => {
      rafRef.current = window.requestAnimationFrame(() => setArcStage("open"));
    });
  };

  const beginArcClose = () => {
    if (hoverTimerRef.current) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    setHoveredIdx(null);
    setArcStage((curr) => (curr === "rest" ? "rest" : "closing"));
    if (closeAnimTimerRef.current) window.clearTimeout(closeAnimTimerRef.current);
    closeAnimTimerRef.current = window.setTimeout(() => {
      setArcStage("rest");
      setDockPeek(false);
    }, 260);
  };

  const handleZoneEnter = () => {
    if (leaveTimerRef.current) {
      window.clearTimeout(leaveTimerRef.current);
      leaveTimerRef.current = null;
    }
    if (closeAnimTimerRef.current) {
      window.clearTimeout(closeAnimTimerRef.current);
      closeAnimTimerRef.current = null;
    }
    if (snap?.docked) setDockPeek(true);
    if (arcStage === "closing") {
      setArcStage("open");
      return;
    }
    if (arcStage === "rest" && !menuOpen && !hasSide) {
      if (hoverTimerRef.current) window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = window.setTimeout(beginArcOpen, 180);
    }
  };

  const handleZoneLeave = () => {
    if (hoverTimerRef.current) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    leaveTimerRef.current = window.setTimeout(() => {
      setMenuOpen(false);
      if (arcStage !== "rest") {
        beginArcClose();
      } else {
        setDockPeek(false);
      }
    }, 220);
  };

  const handleOrbPointerDown = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0 || voiceOn) return;
    const dpr = window.devicePixelRatio || 1;
    const sx = e.screenX * dpr;
    const sy = e.screenY * dpr;
    dragMovedRef.current = false;
    dragRef.current = {
      pointerId: e.pointerId,
      startScreenX: sx,
      startScreenY: sy,
      offsetX: e.clientX * dpr,
      offsetY: e.clientY * dpr,
      dragging: false,
      lastX: sx,
      lastY: sy,
    };
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const flushDragMove = useCallback(() => {
    if (dragInFlightRef.current || !dragPendingRef.current) return;
    const next = dragPendingRef.current;
    dragPendingRef.current = null;
    dragInFlightRef.current = true;
    api
      .moveCapsuleFree(next.tx, next.ty, next.gx, next.gy)
      .catch(() => {})
      .finally(() => {
        dragInFlightRef.current = false;
        if (dragPendingRef.current) flushDragMove();
      });
  }, []);

  const handleOrbPointerMove = (e: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    const dpr = window.devicePixelRatio || 1;
    const sx = e.screenX * dpr;
    const sy = e.screenY * dpr;
    drag.lastX = sx;
    drag.lastY = sy;
    if (!drag.dragging) {
      if (Math.hypot(sx - drag.startScreenX, sy - drag.startScreenY) < 4 * dpr) return;
      drag.dragging = true;
      dragMovedRef.current = true;
      setDragging(true);
      clearTimers();
      if (clickTimerRef.current) {
        window.clearTimeout(clickTimerRef.current);
        clickTimerRef.current = null;
      }
      setMenuOpen(false);
      setArcStage("rest");
      setHoveredIdx(null);
    }
    dragPendingRef.current = {
      tx: Math.round(sx - drag.offsetX),
      ty: Math.round(sy - drag.offsetY),
      gx: Math.round(drag.offsetX),
      gy: Math.round(drag.offsetY),
    };
    flushDragMove();
  };

  const handleOrbPointerUp = (e: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    dragRef.current = null;
    dragPendingRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (drag.dragging) {
      setDragging(false);
      api
        .snapCapsuleCorner(Math.round(drag.lastX), Math.round(drag.lastY))
        .then((corner) => setLocalAnchor(corner))
        .catch(() => {});
    }
  };

  const handleOrbClick = () => {
    if (dragMovedRef.current) {
      dragMovedRef.current = false;
      return;
    }
    // While it listens, a click on the orb means "that's all, send it".
    if (voice.phase === "listening" && voice.target === "assistant") {
      api.voiceFinish().catch(() => {});
      return;
    }
    if (menuOpen) {
      setMenuOpen(false);
      return;
    }
    if (
      snap?.hook_phrase ||
      snap?.visual_state === "UnreadResult" ||
      snap?.visual_state === "Chatting" ||
      snap?.agent_status === "WaitingApproval"
    ) {
      // Opens what the orb is pointing at (a waiting approval, else the parked result) without
      // moving a conversation the user is in for any other reason.
      api.openUnreadSession().catch(() => {});
      return;
    }
    // Single click toggles the panel; double click opens the big window.
    if (clickTimerRef.current) {
      window.clearTimeout(clickTimerRef.current);
      clickTimerRef.current = null;
      api.openWorkspace().catch(() => {});
      return;
    }
    clickTimerRef.current = window.setTimeout(() => {
      clickTimerRef.current = null;
      api.togglePanel().catch(() => {});
    }, 210);
  };

  const handleContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    clearTimers();
    setArcStage("rest");
    setHoveredIdx(null);
    setMenuOpen((prev) => !prev);
  };

  // Files arrive through the native drop target in win/drop_target.rs, with real paths, so
  // the backend can read them and the agent can open them later.
  useEffect(() => {
    const unlisten = api.onFileDrag((ev) => {
      setDragOver(ev.kind === "enter");
      if (ev.kind === "drop") api.stageDroppedPaths(ev.paths).catch(() => {});
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const mood = snap ? moodOf(snap) : "idle";

  // The bubble stays mounted in every state so a request is followed from start to finish.
  const voiceLayer = (
    <div
      style={{
        ...(isRight ? { right: MARGIN - ISLAND_PAD } : { left: MARGIN - ISLAND_PAD }),
        ...(isTop ? { top: MARGIN - ISLAND_PAD } : { bottom: MARGIN - ISLAND_PAD }),
        display: !snap || hidden ? "none" : undefined,
      }}
      className="absolute z-10"
    >
      <VoiceIsland
        voice={voice}
        orbSize={ORB}
        orbMood={mood}
        align={isRight ? "right" : "left"}
        onSize={setIsland}
      />
    </div>
  );

  if (!snap || hidden) return <>{voiceLayer}{null}</>;

  if (snap.docked && !dockPeek && !voiceOn) {
    return (
      <>
        {voiceLayer}
        <div
          className={`w-full h-full flex ${isTop ? "items-start pt-2" : "items-end pb-2"} ${
            isRight ? "justify-end" : "justify-start"
          }`}
        >
          <button
            type="button"
            aria-label="展开 Glimpse"
            onMouseEnter={handleZoneEnter}
            onClick={() => api.setDocked(false)}
            className="orb-dock"
          />
        </div>
      </>
    );
  }

  const isPrivacyClosed = mood === "closed";
  const badge: number | "dot" | null =
    snap.unread_async_count > 0
      ? snap.unread_async_count
      : mood === "unread" || snap.agent_status === "WaitingApproval"
        ? "dot"
        : null;
  const curLayout = computeLayout();
  const winW = curLayout?.w ?? REST_SIZE[0];
  const winH = curLayout?.h ?? REST_SIZE[1];
  const arcOpen = arcStage === "open" && !menuOpen && !hasSide && !voiceOn;

  const actions = [
    {
      title: "扫一眼",
      icon: <ScanIcon className="w-3.5 h-3.5" />,
      onClick: () => {
        beginArcClose();
        api.triggerManualScan();
      },
    },
    {
      title: isPrivacyClosed ? "恢复视觉" : "闭眼 15 分钟",
      icon: isPrivacyClosed ? <EyeIcon className="w-3.5 h-3.5" /> : <EyeOffIcon className="w-3.5 h-3.5" />,
      onClick: () => {
        beginArcClose();
        if (isPrivacyClosed) {
          api.clearTempPrivacy();
        } else {
          api.setTempPrivacy(15);
        }
      },
    },
    {
      title: "藏到屏幕边缘",
      icon: <DockIcon className="w-3.5 h-3.5" />,
      onClick: () => {
        clearTimers();
        setArcStage("rest");
        setDockPeek(false);
        api.setDocked(!snap.docked);
      },
    },
    {
      title: `模式 · ${MODE_LABEL[snap.mode]}`,
      icon: <ModeIcon className="w-3.5 h-3.5" />,
      onClick: () => api.setMode(NEXT_MODE[snap.mode]),
    },
  ];

  const menuItems = [
    {
      key: "scan",
      icon: <ScanIcon className="w-3.5 h-3.5" />,
      label: "扫一眼",
      hint: "Alt+Shift+G" as string | null,
      onClick: () => api.triggerManualScan(),
    },
    {
      key: "privacy",
      icon: snap.temp_privacy_until ? <EyeIcon className="w-3.5 h-3.5" /> : <EyeOffIcon className="w-3.5 h-3.5" />,
      label: snap.temp_privacy_until ? "恢复扫描" : "临时闭眼 15 分钟",
      hint: null as string | null,
      onClick: () => (snap.temp_privacy_until ? api.clearTempPrivacy() : api.setTempPrivacy(15)),
    },
    {
      key: "mode",
      icon: <ModeIcon className="w-3.5 h-3.5" />,
      label: "切换模式",
      hint: MODE_LABEL[snap.mode],
      onClick: () => api.setMode(NEXT_MODE[snap.mode]),
    },
    {
      key: "dock",
      icon: <DockIcon className="w-3.5 h-3.5" />,
      label: snap.docked ? "取消藏边" : "藏到屏幕边缘",
      hint: null,
      onClick: () => {
        setDockPeek(false);
        api.setDocked(!snap.docked);
      },
    },
    {
      key: "anchor",
      icon: <ChevronRightIcon className="w-3.5 h-3.5" />,
      label: "切换悬浮位置",
      hint:
        orbAnchor === "right"
          ? "右边缘"
          : orbAnchor === "left"
            ? "左边缘"
            : orbAnchor === "top"
              ? "上边缘"
              : orbAnchor === "bottom"
                ? "下边缘"
                : orbAnchor === "bottom-right"
                  ? "右下"
                  : orbAnchor === "top-right"
                    ? "右上"
                    : orbAnchor === "top-left"
                      ? "左上"
                      : orbAnchor === "mid-left"
                        ? "左中"
                        : "左下",
      onClick: () => {
        const order = ["bottom-left", "bottom-right", "top-right", "top-left"];
        const next = order[(order.indexOf(orbAnchor) + 1) % order.length];
        setLocalAnchor(next);
        api.setOrbAnchor(next).catch(() => {});
      },
    },
    {
      key: "settings",
      icon: <SettingsIcon className="w-3.5 h-3.5" />,
      label: "打开设置",
      hint: null,
      onClick: () => {
        api.openWorkspaceSettings("model").catch(() => {});
      },
    },
  ];

  const dimmed = snap.video_dimmed && !arcActive && !menuOpen && !dragOver;

  return (
    <>
    {voiceLayer}
    <div
      onMouseEnter={handleZoneEnter}
      onMouseLeave={handleZoneLeave}
      className={`relative w-full h-full select-none transition-opacity duration-150 ${
        altPassthrough ? "opacity-25 pointer-events-none" : dimmed ? "opacity-30 hover:opacity-100" : ""
      }`}
    >
      {/* Right-click menu, stacked above the orb */}
      {menuOpen && (
        <div
          role="menu"
          style={{
            ...(isRight ? { right: MARGIN } : { left: MARGIN }),
            ...(isTop ? { top: MARGIN + ORB + 8 } : { bottom: MARGIN + ORB + 8 }),
          }}
          className="orb-surface orb-pop-up absolute w-[184px] rounded-[10px] p-1 text-[12px]"
        >
          {menuItems.map((item, i) => (
            <div key={item.key}>
              {i === menuItems.length - 1 && <div className="my-1 mx-1.5 border-t border-white/10" />}
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setMenuOpen(false);
                  item.onClick();
                }}
                className="w-full h-7 px-2 rounded-[6px] text-left hover:bg-white/10 flex items-center gap-2 cursor-pointer"
              >
                <span className="text-zinc-400 shrink-0">{item.icon}</span>
                <span className="flex-1 truncate">{item.label}</span>
                {item.hint && <span className="text-[11px] text-zinc-400 shrink-0">{item.hint}</span>}
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Side column: approval request and/or hook phrase, aligned to the orb's row */}
      {hasSide && !menuOpen && (
        <div
          style={{
            ...(isRight ? { right: SIDE_LEFT } : { left: SIDE_LEFT }),
            ...(isTop ? { top: MARGIN } : { bottom: MARGIN }),
            maxWidth: SIDE_WIDTH - SIDE_LEFT - 8,
          }}
          className={`absolute flex flex-col gap-2 ${isRight ? "items-end" : "items-start"}`}
        >
          {approval && (
            <div className="orb-surface orb-pop h-[34px] flex items-center gap-2.5 rounded-full pl-3.5 pr-1">
              <span title={approval.label} className="text-[12px] text-zinc-100 whitespace-nowrap truncate max-w-[170px]">
                {approval.label}
              </span>
              {/* 4px between the buttons, matching the 4px they keep from the pill's edge. */}
              <span className="flex items-center gap-1">
              <button
                type="button"
                title="批准"
                onClick={() => api.respondApproval(approval.id, true).catch(() => {})}
                className="w-[26px] h-[26px] rounded-full bg-[#2563eb] hover:bg-[#1d4ed8] text-white flex items-center justify-center cursor-pointer transition-colors"
              >
                <CheckIcon className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                title="拒绝"
                onClick={() => api.respondApproval(approval.id, false).catch(() => {})}
                className="w-[26px] h-[26px] rounded-full bg-white/10 hover:bg-white/20 text-zinc-200 flex items-center justify-center cursor-pointer transition-colors"
              >
                <CloseIcon className="w-3.5 h-3.5" />
              </button>
              </span>
            </div>
          )}
          {displayPhrase && (
            <button
              type="button"
              onClick={handleOrbClick}
              onContextMenu={handleContextMenu}
              className="orb-surface orb-pop h-[34px] max-w-full flex items-center gap-1.5 rounded-[12px] pl-3 pr-2 text-[12px] text-zinc-100 cursor-pointer hover:bg-[#26262a]"
            >
              <span className="truncate">{displayPhrase}</span>
              {!dragOver && <ChevronRightIcon className="w-3.5 h-3.5 text-zinc-400 shrink-0" />}
            </button>
          )}
        </div>
      )}

      {/* Arc of quick actions fanning out from the orb */}
      {arcActive &&
        !menuOpen &&
        !hasSide &&
        !voiceOn &&
        actions.map((a, idx) => {
          const p = arcPoint(idx, winW, winH, isRight, isTop);
          return (
            <div key={a.title}>
              {hoveredIdx === idx && arcOpen && (
                <div style={tipPlacement(idx, winW, winH, isRight, isTop)} className="orb-tip absolute pointer-events-none">
                  {a.title}
                </div>
              )}
              <button
                type="button"
                aria-label={a.title}
                onMouseEnter={() => setHoveredIdx(idx)}
                onMouseLeave={() => setHoveredIdx((v) => (v === idx ? null : v))}
                onClick={a.onClick}
                style={{
                  left: p.x - ACTION / 2,
                  top: p.y - ACTION / 2,
                  transform: arcOpen ? "translate(0, 0) scale(1)" : `translate(${p.dx}px, ${p.dy}px) scale(0.4)`,
                  opacity: arcOpen ? 1 : 0,
                  pointerEvents: arcOpen ? "auto" : "none",
                  transitionDelay: arcOpen ? `${idx * 30}ms` : `${(3 - idx) * 20}ms`,
                }}
                className="orb-action absolute"
              >
                {a.icon}
              </button>
            </div>
          );
        })}

      {/* The orb itself (drag to any of the 4 screen corners) */}
      <button
        type="button"
        aria-label="Glimpse 助手"
        onPointerDown={handleOrbPointerDown}
        onPointerMove={handleOrbPointerMove}
        onPointerUp={handleOrbPointerUp}
        onPointerCancel={handleOrbPointerUp}
        onClick={handleOrbClick}
        onContextMenu={handleContextMenu}
        style={{
          ...(isRight ? { right: MARGIN } : { left: MARGIN }),
          ...(isTop ? { top: MARGIN } : { bottom: MARGIN }),
          width: ORB,
          height: ORB,
          touchAction: "none",
          transition: dragging ? "none" : undefined,
          // The orb breathes with the voice while it listens.
          transform: voiceOn && voice.phase === "listening" ? `scale(${1 + Math.min(1, voice.level) * 0.22})` : undefined,
        }}
        className={`absolute z-20 rounded-full ${dragging ? "cursor-grabbing" : "cursor-pointer transition-transform duration-75"}`}
      >
        <Orb
          mood={mood}
          dragOver={dragOver}
          badge={badge}
          agent={snap.agent_enabled || snap.agent_status !== "Off" ? snap.agent_status : null}
        />
      </button>
    </div>
    </>
  );
}
