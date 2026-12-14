export type ProviderId = "deepseek" | "openai" | "anthropic";

export interface ProviderPreset {
  id: ProviderId;
  label: string;
  protocol: "openai" | "anthropic";
  baseUrl: string;
  defaultModel: string;
  models: string[];
  description: string;
}

export const PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    protocol: "openai",
    baseUrl: "https://api.deepseek.com/v1",
    defaultModel: "deepseek-chat",
    models: ["deepseek-chat", "deepseek-reasoner"],
    description: "OpenAI-compatible DeepSeek API",
  },
  {
    id: "openai",
    label: "OpenAI",
    protocol: "openai",
    baseUrl: "https://api.openai.com/v1",
    defaultModel: "gpt-4o",
    models: ["gpt-4o"],
    description: "Official OpenAI API",
  },
  {
    id: "anthropic",
    label: "Anthropic",
    protocol: "anthropic",
    baseUrl: "https://api.anthropic.com",
    defaultModel: "claude-sonnet-4-20250514",
    models: ["claude-sonnet-4-20250514", "claude-opus-4-20250514"],
    description: "Anthropic API",
  },
];
