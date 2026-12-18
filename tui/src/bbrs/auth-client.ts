import { spawn } from "node:child_process";

export class AuthClient {
  constructor(
    private readonly binary: string,
    private readonly cwd: string,
  ) {}

  async setApiKey(profile: string, secret: string): Promise<void> {
    await this.run(["auth", "set-api-key", "--profile", profile], secret);
  }

  async removeApiKey(profile: string): Promise<void> {
    await this.run(["auth", "remove-api-key", "--profile", profile]);
  }

  async status(profile: string): Promise<{ api_key_configured: boolean }> {
    const output = await this.run(
      ["auth", "status", "--profile", profile],
      undefined,
      true,
    );
    return JSON.parse(output) as { api_key_configured: boolean };
  }

  private async run(
    args: string[],
    stdin?: string,
    captureStdout = false,
  ): Promise<string> {
    return await new Promise((resolve, reject) => {
      const child = spawn(this.binary, args, {
        cwd: this.cwd,
        env: process.env,
        windowsHide: true,
        stdio: ["pipe", "pipe", "pipe"],
      });
      let stdout = "";
      let stderr = "";
      child.stdout.setEncoding("utf8");
      child.stderr.setEncoding("utf8");
      child.stdout.on("data", (chunk: string) => (stdout += chunk));
      child.stderr.on("data", (chunk: string) => (stderr += chunk));
      child.once("error", reject);
      child.once("close", (code) => {
        if (code === 0) {
          resolve(captureStdout ? stdout.trim() : "");
        } else {
          reject(
            new Error(
              stderr.trim() || `bbrs auth exited with code ${String(code)}`,
            ),
          );
        }
      });
      if (stdin !== undefined) {
        child.stdin.end(`${stdin}\n`);
      } else {
        child.stdin.end();
      }
    });
  }
}
