import { Parser } from 'htmlparser2';
import { safeFetch } from './ssrf.js';

export interface UrlMetadata {
  title: string | null;
  description: string | null;
  image: string | null;
  siteName: string | null;
  url: string;
  /** Set when the URL itself is a direct media resource (image/video/audio) */
  contentType?: string;
  /** Extracted from og:image:width — only present for HTML pages with OG tags */
  imageWidth?: number;
  /** Extracted from og:image:height — only present for HTML pages with OG tags */
  imageHeight?: number;
}

/** The page's <title> text and the first `content` of each meta property and name. */
function readHead(html: string): { title: string; property: Map<string, string>; name: Map<string, string> } {
  const head = { title: '', property: new Map<string, string>(), name: new Map<string, string>() };
  let titleDepth = 0;
  const parser = new Parser({
    onopentag(tag, attributes) {
      if (tag === 'title') titleDepth += 1;
      if (tag !== 'meta') return;
      for (const key of ['property', 'name'] as const) {
        const value = attributes[key];
        // The first element wins even when its content is empty or missing.
        if (value !== undefined && !head[key].has(value)) head[key].set(value, attributes.content ?? '');
      }
    },
    ontext(text) {
      if (titleDepth > 0) head.title += text;
    },
    onclosetag(tag) {
      if (tag === 'title') titleDepth -= 1;
    },
  });
  parser.end(html);
  return head;
}

export async function fetchUrlMetadata(url: string): Promise<UrlMetadata | null> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 5000);
  let response: Response | undefined;
  let reader: ReadableStreamDefaultReader<Uint8Array> | undefined;
  try {
    response = await safeFetch(url, {
      headers: {
        'User-Agent': 'BackspaceBot/1.0',
      },
      signal: controller.signal,
    });

    if (!response.ok) {
      return null;
    }

    // If the response is a direct media file (image/video/audio), return early
    // with the content type — don't try to parse it as HTML
    const responseContentType = response.headers.get('content-type') ?? '';
    if (responseContentType.startsWith('image/') || responseContentType.startsWith('video/') || responseContentType.startsWith('audio/')) {
      return { title: null, description: null, image: null, siteName: null, url, contentType: responseContentType };
    }

    // Early exit if Content-Length > 512KB
    const contentLength = parseInt(response.headers.get('content-length') ?? '0', 10);
    if (contentLength > 512_000) {
      return null;
    }

    // Stream-read the body with a hard 512KB byte limit to prevent OOM from chunked responses
    if (!response.body) return null;
    reader = response.body.getReader();
    const decoder = new TextDecoder();
    let html = '';
    let bytesRead = 0;
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      bytesRead += value.length;
      if (bytesRead > 512_000) {
        return null;
      }
      html += decoder.decode(value, { stream: true });
    }
    html += decoder.decode(); // flush remaining

    const head = readHead(html);

    const rawWidth = head.property.get('og:image:width');
    const rawHeight = head.property.get('og:image:height');
    const parsedWidth = rawWidth ? parseInt(rawWidth, 10) : NaN;
    const parsedHeight = rawHeight ? parseInt(rawHeight, 10) : NaN;

    const metadata: UrlMetadata = {
      title: head.property.get('og:title') || head.title || null,
      description:
        head.property.get('og:description') ||
        head.name.get('description') ||
        null,
      image: head.property.get('og:image') || null,
      siteName: head.property.get('og:site_name') || null,
      url,
      imageWidth: Number.isFinite(parsedWidth) && parsedWidth > 0 ? parsedWidth : undefined,
      imageHeight: Number.isFinite(parsedHeight) && parsedHeight > 0 ? parsedHeight : undefined,
    };

    return metadata;
  } catch {
    return null;
  } finally {
    clearTimeout(timeout);
    controller.abort();
    try {
      if (reader) await reader.cancel();
      else await response?.body?.cancel();
    } catch { /* An aborted/errored body is already released by the transport. */ }
    finally { reader?.releaseLock(); }
  }
}
