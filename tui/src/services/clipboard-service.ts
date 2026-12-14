export class ClipboardService {
  copy(text: string): boolean {
    try {
      const encoded = Buffer.from(text, "utf8").toString("base64");
      process.stdout.write(`\u001b]52;c;${encoded}\u0007`);
      return true;
    } catch {
      return false;
    }
  }
}
