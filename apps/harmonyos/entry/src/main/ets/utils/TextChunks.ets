export function textChunks(text: string): string[] {
  const limit = 2000;
  if (text.length <= limit) {
    return [text];
  }
  const parts: string[] = [];
  for (let i = 0; i < text.length; i += limit) {
    parts.push(text.substring(i, Math.min(i + limit, text.length)));
  }
  return parts;
}
