import { Box, Text } from "ink";
import { useCallback, useRef, useState } from "react";

import { AuthClient } from "../../bbrs/auth-client";
import { PROVIDER_PRESETS, type ProviderPreset } from "../../providers/presets";
import { useStableInput } from "../hooks/useStableInput";
import { getCurrentTheme } from "../theme";

export interface ProviderLaunchConfig {
  profile: string;
  provider: ProviderPreset["protocol"];
  model: string;
  baseUrl: string;
}

export interface ProviderSetupProps {
  binary: string;
  cwd: string;
  onComplete(config: ProviderLaunchConfig): void;
  onExit(): void;
}

type Step = "provider" | "model" | "secret";

export function ProviderSetup({
  binary,
  cwd,
  onComplete,
  onExit,
}: ProviderSetupProps) {
  const [step, setStep] = useState<Step>("provider");
  const [providerIndex, setProviderIndex] = useState(0);
  const [modelIndex, setModelIndex] = useState(0);
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const secret = useRef("");
  const [, rerender] = useState(0);

  const provider = PROVIDER_PRESETS[providerIndex];
  const model = provider.models[modelIndex] ?? provider.defaultModel;

  const completeWithStoredKey = useCallback(async () => {
    if (saving) {
      return;
    }
    setSaving(true);
    setError(undefined);
    try {
      const status = await new AuthClient(binary, cwd).status(provider.id);
      if (status.api_key_configured) {
        onComplete({
          profile: provider.id,
          provider: provider.protocol,
          model,
          baseUrl: provider.baseUrl,
        });
        return;
      }
      setStep("secret");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      setStep("secret");
    } finally {
      setSaving(false);
    }
  }, [binary, cwd, model, onComplete, provider, saving]);

  const submitSecret = useCallback(async () => {
    if (saving || secret.current.length === 0) {
      return;
    }
    setSaving(true);
    setError(undefined);
    try {
      await new AuthClient(binary, cwd).setApiKey(provider.id, secret.current);
      secret.current = "";
      onComplete({
        profile: provider.id,
        provider: provider.protocol,
        model,
        baseUrl: provider.baseUrl,
      });
    } catch (cause) {
      secret.current = "";
      setError(cause instanceof Error ? cause.message : String(cause));
      setSaving(false);
      rerender((value) => value + 1);
    }
  }, [binary, cwd, model, onComplete, provider, saving]);

  useStableInput((input, key) => {
    if (key.ctrl && (input === "c" || input === "C")) {
      onExit();
      return;
    }
    if (saving) {
      return;
    }
    if (step === "provider") {
      if (key.upArrow) {
        setProviderIndex((index) => Math.max(0, index - 1));
      } else if (key.downArrow) {
        setProviderIndex((index) =>
          Math.min(PROVIDER_PRESETS.length - 1, index + 1),
        );
      } else if (key.return) {
        setModelIndex(0);
        setStep("model");
      }
      return;
    }

    if (step === "model") {
      if (key.escape) {
        setStep("provider");
      } else if (key.upArrow) {
        setModelIndex((index) => Math.max(0, index - 1));
      } else if (key.downArrow) {
        setModelIndex((index) =>
          Math.min(provider.models.length - 1, index + 1),
        );
      } else if (key.return) {
        void completeWithStoredKey();
      }
      return;
    }

    if (key.escape) {
      secret.current = "";
      setStep("model");
    } else if (key.return) {
      void submitSecret();
    } else if (key.backspace || key.delete) {
      secret.current = secret.current.slice(0, -1);
      rerender((value) => value + 1);
    } else if (!key.ctrl && !key.meta && input.length > 0) {
      secret.current += input.replace(/[\r\n]/g, "");
      rerender((value) => value + 1);
    }
  });

  return (
    <Box flexDirection="column" marginTop={1}>
      <Box
        flexDirection="column"
        borderStyle="round"
        borderColor={getCurrentTheme().accent}
        paddingX={1}
      >
        {step === "provider" && (
          <>
            <Text bold>Choose a provider</Text>
            <Box marginTop={1} flexDirection="column">
              {PROVIDER_PRESETS.map((item, index) => (
                <Text
                  key={item.id}
                  color={
                    index === providerIndex
                      ? getCurrentTheme().accent
                      : undefined
                  }
                >
                  {index === providerIndex ? "> " : "  "}
                  {item.label} — {item.description}
                </Text>
              ))}
            </Box>
            <Box marginTop={1}>
              <Text dimColor>Arrow keys to select · Enter to continue</Text>
            </Box>
          </>
        )}

        {step === "model" && (
          <>
            <Text bold>{provider.label} model</Text>
            <Box marginTop={1} flexDirection="column">
              {provider.models.map((item, index) => (
                <Text
                  key={item}
                  color={
                    index === modelIndex ? getCurrentTheme().accent : undefined
                  }
                >
                  {index === modelIndex ? "> " : "  "}
                  {item}
                </Text>
              ))}
            </Box>
            <Box marginTop={1}>
              <Text dimColor>
                Arrow keys to select · Enter to continue · Esc to go back
              </Text>
            </Box>
            {saving ? (
              <Text color={getCurrentTheme().warning}>
                Checking saved credential…
              </Text>
            ) : null}
          </>
        )}

        {step === "secret" && (
          <>
            <Text bold>{provider.label} API Key</Text>
            <Text color={getCurrentTheme().secondary}>
              Base URL: {provider.baseUrl}
            </Text>
            <Text color={getCurrentTheme().secondary}>Model: {model}</Text>
            <Box marginTop={1}>
              <Text>API Key: </Text>
              <Text color={getCurrentTheme().accent}>
                {secret.current.length > 0 ? "••••••••" : ""}
              </Text>
              {secret.current.length === 0 ? (
                <Text dimColor>paste or type your key</Text>
              ) : null}
            </Box>
            {saving ? (
              <Text color={getCurrentTheme().warning}>
                Saving to credential manager…
              </Text>
            ) : null}
            {error ? (
              <Text color={getCurrentTheme().error}>{error}</Text>
            ) : null}
            <Box marginTop={1}>
              <Text dimColor>
                Enter to save · Esc to go back · input is never added to chat
                history
              </Text>
            </Box>
          </>
        )}
      </Box>
    </Box>
  );
}
