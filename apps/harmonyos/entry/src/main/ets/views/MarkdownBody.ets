class MdSpan {
  text: string = '';
  bold: boolean = false;
  code: boolean = false;
}

class MdBlock {
  kind: string = 'p';
  text: string = '';
  spans: MdSpan[] = [];
}

@Component
export struct MarkdownBody {
  @Prop text: string = '';

  build() {
    Column() {
      ForEach(parseMarkdown(this.text), (block: MdBlock, index: number) => {
        if (block.kind === 'code') {
          Text(block.text)
            .fontSize(13)
            .fontColor($r('app.color.text_primary'))
            .fontFamily('monospace')
            .width('100%')
            .padding(10)
            .margin({ top: index === 0 ? 0 : 8 })
            .borderRadius(8)
            .backgroundColor($r('app.color.chat_tool'))
            .wordBreak(WordBreak.BREAK_ALL)
            .copyOption(CopyOptions.InApp)
        } else {
          Text() {
            ForEach(block.spans, (span: MdSpan) => {
              Span(span.text)
                .fontSize(fontFor(block.kind))
                .fontColor($r('app.color.text_primary'))
                .fontWeight(span.bold || block.kind === 'h1' || block.kind === 'h2' || block.kind === 'h3' ? FontWeight.Medium : FontWeight.Normal)
                .fontFamily(span.code ? 'monospace' : 'HarmonyOS Sans')
            }, (span: MdSpan, spanIndex: number) => `${spanIndex}:${span.text.length}:${span.bold ? 1 : 0}`)
          }
          .width('100%')
          .margin({ top: index === 0 ? 0 : 8, left: block.kind === 'quote' ? 8 : 0 })
          .wordBreak(WordBreak.BREAK_ALL)
          .copyOption(CopyOptions.InApp)
        }
      }, (block: MdBlock, index: number) => `${index}:${block.kind}:${block.text.length}:${block.spans.length}`)
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
  }
}

function fontFor(kind: string): number {
  if (kind === 'h1') {
    return 22;
  }
  if (kind === 'h2') {
    return 18;
  }
  if (kind === 'h3') {
    return 16;
  }
  return 15;
}

function parseMarkdown(source: string): MdBlock[] {
  const normalized = source.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const lines = normalized.split('\n');
  const blocks: MdBlock[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.trim().length === 0) {
      i++;
      continue;
    }
    if (line.startsWith('```')) {
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].startsWith('```')) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) {
        i++;
      }
      const block = new MdBlock();
      block.kind = 'code';
      block.text = codeLines.join('\n');
      blocks.push(block);
      continue;
    }
    const heading = headingKind(line);
    if (heading.length > 0) {
      blocks.push(textBlock(heading, headingBody(line)));
      i++;
      continue;
    }
    if (line.startsWith('> ')) {
      blocks.push(textBlock('quote', line.substring(2)));
      i++;
      continue;
    }
    const marker = listMarker(line);
    if (marker.length > 0) {
      blocks.push(textBlock('li', `${marker}${line.substring(listMarkerWidth(line)).trim()}`));
      i++;
      continue;
    }
    const para: string[] = [];
    while (i < lines.length && lines[i].trim().length > 0 && !lines[i].startsWith('```') &&
      headingKind(lines[i]).length === 0 && !lines[i].startsWith('> ') && listMarker(lines[i]).length === 0) {
      para.push(lines[i].trim());
      i++;
    }
    blocks.push(textBlock('p', para.join(' ')));
  }
  return blocks;
}

function textBlock(kind: string, text: string): MdBlock {
  const block = new MdBlock();
  block.kind = kind;
  block.text = text;
  block.spans = inlineSpans(text);
  return block;
}

function headingKind(line: string): string {
  if (line.startsWith('### ')) {
    return 'h3';
  }
  if (line.startsWith('## ')) {
    return 'h2';
  }
  if (line.startsWith('# ')) {
    return 'h1';
  }
  return '';
}

function headingBody(line: string): string {
  if (line.startsWith('### ')) {
    return line.substring(4).trim();
  }
  if (line.startsWith('## ')) {
    return line.substring(3).trim();
  }
  if (line.startsWith('# ')) {
    return line.substring(2).trim();
  }
  return line.trim();
}

function listMarker(line: string): string {
  if (line.startsWith('- ') || line.startsWith('* ') || line.startsWith('+ ')) {
    return '• ';
  }
  let n = 0;
  while (n < line.length && line.charAt(n) >= '0' && line.charAt(n) <= '9') {
    n++;
  }
  if (n > 0 && n < line.length - 1 && line.charAt(n) === '.' && line.charAt(n + 1) === ' ') {
    return `${line.substring(0, n)}. `;
  }
  return '';
}

function listMarkerWidth(line: string): number {
  if (line.startsWith('- ') || line.startsWith('* ') || line.startsWith('+ ')) {
    return 2;
  }
  let n = 0;
  while (n < line.length && line.charAt(n) >= '0' && line.charAt(n) <= '9') {
    n++;
  }
  if (n > 0 && line.charAt(n) === '.' && line.charAt(n + 1) === ' ') {
    return n + 2;
  }
  return 0;
}

function inlineSpans(text: string): MdSpan[] {
  const spans: MdSpan[] = [];
  let buf = '';
  let i = 0;
  while (i < text.length) {
    if (text.charAt(i) === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i) {
        pushSpan(spans, buf, false, false);
        buf = '';
        pushSpan(spans, text.substring(i + 1, end), false, true);
        i = end + 1;
        continue;
      }
    }
    if (text.startsWith('**', i)) {
      const end = text.indexOf('**', i + 2);
      if (end > i) {
        pushSpan(spans, buf, false, false);
        buf = '';
        pushSpan(spans, text.substring(i + 2, end), true, false);
        i = end + 2;
        continue;
      }
    }
    buf += text.charAt(i);
    i++;
  }
  pushSpan(spans, buf, false, false);
  if (spans.length === 0) {
    pushSpan(spans, text, false, false);
  }
  return spans;
}

function pushSpan(spans: MdSpan[], text: string, bold: boolean, code: boolean): void {
  if (text.length === 0) {
    return;
  }
  const span = new MdSpan();
  span.text = text;
  span.bold = bold;
  span.code = code;
  spans.push(span);
}
