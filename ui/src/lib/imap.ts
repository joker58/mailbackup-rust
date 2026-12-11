/**
 * IMAP mailbox names use modified UTF-7 (RFC 3501 §5.1.3), not UTF-8.
 * Servers can return e.g. `&BCEEPQQ4BDo-` for `1Сник`. The archive stores the
 * protocol name for restore and filtering; this is display-only decoding.
 */
export function decodeImapFolder(value: string): string {
  if (!value.includes("&")) return value;
  let output = "";
  let index = 0;
  while (index < value.length) {
    const char = value[index];
    if (char !== "&") {
      output += char;
      index += 1;
      continue;
    }
    const end = value.indexOf("-", index + 1);
    if (end < 0) return value;
    const token = value.slice(index + 1, end);
    if (token === "") {
      output += "&";
      index = end + 1;
      continue;
    }
    try {
      let base64 = token.replace(/,/g, "/");
      while (base64.length % 4 !== 0) base64 += "=";
      const binary = atob(base64);
      const units: number[] = [];
      for (let offset = 0; offset + 1 < binary.length; offset += 2) {
        units.push((binary.charCodeAt(offset) << 8) | binary.charCodeAt(offset + 1));
      }
      output += String.fromCharCode(...units);
    } catch {
      return value;
    }
    index = end + 1;
  }
  return output;
}
