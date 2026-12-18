import InkMarkdown from "./InkMarkdown";

export interface LLMMessageProps {
  markdown: string;
  width?: number;
}

export function LLMMessage({ markdown, width }: LLMMessageProps) {
  return <InkMarkdown width={width}>{markdown}</InkMarkdown>;
}

export default LLMMessage;
