import { memo, useState, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { CheckIcon, CopyIcon } from "./icons";
import { useCopyFeedback } from "./useCopyFeedback";

function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [copied, markCopied] = useCopyFeedback();
  const [wrap, setWrap] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const lineCount = code ? code.split("\n").length : 1;

  const handleCopy = () => {
    const done = () => markCopied(true);
    if (navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(code).then(done).catch(() => {});
    } else {
      done();
    }
  };

  return (
    <div className="md-code my-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-canvas)] overflow-hidden">
      <div className="md-code-bar h-6 px-2.5 border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)] flex items-center justify-between text-[10px] text-[var(--text-muted)]">
        <span className="font-mono-num uppercase">
          {lang || "code"} · {lineCount} 行
        </span>
        <div className="flex items-center gap-2.5">
          {lineCount > 14 && (
            <button
              type="button"
              onClick={() => setCollapsed((v) => !v)}
              className="hover:text-[var(--text-primary)] transition-colors cursor-pointer"
            >
              {collapsed ? "展开" : "折叠"}
            </button>
          )}
          <button
            type="button"
            onClick={() => setWrap((v) => !v)}
            className="hover:text-[var(--text-primary)] transition-colors cursor-pointer"
          >
            {wrap ? "不换行" : "换行"}
          </button>
          <button
            type="button"
            onClick={handleCopy}
            className="flex items-center gap-1 hover:text-[var(--text-primary)] transition-colors cursor-pointer"
          >
            {copied ? <CheckIcon className="w-3 h-3 text-[var(--accent-text,var(--accent))]" /> : <CopyIcon className="w-3 h-3" />}
            <span>{copied ? "已复制" : "复制"}</span>
          </button>
        </div>
      </div>
      {collapsed ? (
        <button
          type="button"
          onClick={() => setCollapsed(false)}
          className="md-code-body w-full px-2.5 py-1.5 text-left text-[11px] font-mono-num text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
        >
          已折叠 {lineCount} 行代码 · 点击展开
        </button>
      ) : (
        <pre
          className={`md-code-body p-2.5 text-[11px] leading-relaxed font-mono-num text-[var(--text-primary)] ${
            wrap ? "whitespace-pre-wrap break-all" : "overflow-x-auto glass-scroll"
          }`}
        >
          <code>{code}</code>
        </pre>
      )}
    </div>
  );
}

function textOf(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  return "";
}

const COMPONENTS: Components = {
  p: ({ children }) => <p className="my-1">{children}</p>,
  h1: ({ children }) => <div className="text-[1.08em] font-semibold text-[var(--text-primary)] pt-1.5 pb-0.5">{children}</div>,
  h2: ({ children }) => <div className="text-[1.08em] font-semibold text-[var(--text-primary)] pt-1.5 pb-0.5">{children}</div>,
  h3: ({ children }) => <div className="font-semibold text-[var(--text-primary)] pt-1 pb-0.5">{children}</div>,
  h4: ({ children }) => <div className="font-semibold text-[var(--text-primary)] pt-1">{children}</div>,
  ul: ({ children }) => <ul className="my-1 pl-4 list-disc marker:text-[var(--text-muted)] space-y-0.5">{children}</ul>,
  ol: ({ children }) => <ol className="my-1 pl-5 list-decimal marker:text-[var(--text-muted)] space-y-0.5">{children}</ol>,
  li: ({ children }) => <li className="pl-0.5">{children}</li>,
  strong: ({ children }) => <strong className="font-semibold text-[var(--text-primary)]">{children}</strong>,
  a: ({ href, children }) => (
    <a href={href} target="_blank" rel="noreferrer" className="text-[var(--accent-text,var(--accent))] hover:underline underline-offset-2 [overflow-wrap:anywhere]">
      {children}
    </a>
  ),
  // Quotes carry side notes (status lines, fallbacks), so they read as muted secondary text.
  blockquote: ({ children }) => (
    <div className="my-1 text-[0.92em] text-[var(--text-muted)] [&_p]:my-0.5">{children}</div>
  ),
  hr: () => <div className="my-2 h-px bg-[var(--border-hairline)]" />,
  table: ({ children }) => (
    <div className="md-table my-2 overflow-x-auto glass-scroll rounded-[6px] border border-[var(--border-hairline)]">
      <table className="w-full border-collapse text-[0.95em]">{children}</table>
    </div>
  ),
  thead: ({ children }) => <thead className="bg-[var(--bg-subtle)]">{children}</thead>,
  th: ({ children, style }) => (
    <th style={style} className="px-2 py-1 text-left font-semibold text-[var(--text-primary)] border-b border-[var(--border-hairline)] whitespace-nowrap">
      {children}
    </th>
  ),
  td: ({ children, style }) => (
    <td style={style} className="px-2 py-1 align-top border-b border-[var(--border-hairline)] [tr:last-child_&]:border-b-0">
      {children}
    </td>
  ),
  pre: ({ children }) => <>{children}</>,
  code: ({ className, children }) => {
    const lang = /language-([\w+-]+)/.exec(className ?? "")?.[1];
    const code = textOf(children);
    // Fenced blocks always end with a newline or carry a language; inline code does neither.
    if (lang || code.includes("\n")) {
      return <CodeBlock lang={lang ?? ""} code={code.replace(/\n$/, "")} />;
    }
    return (
      <code className="md-inline px-1 py-0.5 mx-0.5 rounded bg-[var(--bg-subtle)] border border-[var(--border-hairline)] font-mono-num text-[0.88em] [overflow-wrap:anywhere]">
        {children}
      </code>
    );
  },
};

/** Parsed again only when its text changes: a reply redraws everything above it with every token. */
export const MarkdownView = memo(function MarkdownView({ content }: { content: string }) {
  return (
    <div className="min-w-0 max-w-full break-words [overflow-wrap:anywhere] [text-wrap:pretty] leading-relaxed">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={COMPONENTS}>
        {content}
      </ReactMarkdown>
    </div>
  );
});
