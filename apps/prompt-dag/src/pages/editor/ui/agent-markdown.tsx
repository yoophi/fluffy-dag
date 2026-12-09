import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

/** An agent's reply, rendered as Markdown. Links open outside the app. */
export default function AgentMarkdown({ text }: { text: string }) {
  return <div className="agent-message-agent">
    <ReactMarkdown remarkPlugins={[remarkGfm]} components={{
      a: ({ children, href }) => <a href={href} target="_blank" rel="noreferrer">{children}</a>,
    }}>{text}</ReactMarkdown>
  </div>;
}
