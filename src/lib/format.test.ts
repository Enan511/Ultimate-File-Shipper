import { describe, expect, it } from 'vitest';
import { formatBytes, formatUptime, pathsFromText, shareUrl } from './format';

describe('sharing links and pasted paths', () => {
  it('keeps a PIN in the URL fragment, never in the query', () => {
    const link = new URL(shareUrl('http://192.168.1.5:8080', 'file-id', '4821'));
    expect(link.searchParams.get('file')).toBe('file-id');
    expect(link.searchParams.has('pin')).toBe(false);
    expect(link.hash).toBe('#pin=4821');
    expect(new URL(shareUrl('https://calm-lake.trycloudflare.com')).hash).toBe('');
  });
  it('preserves spaces and strips only wrapping path quotes', () => {
    expect(pathsFromText('"C:\\My Files\\a.txt"\r\nD:\\Photos\nD:\\Photos\n')).toEqual([
      'C:\\My Files\\a.txt',
      'D:\\Photos',
    ]);
  });
  it('formats empty, large and long-running telemetry', () => {
    expect(formatBytes(12e9)).toBe('12.0 GB');
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(Infinity)).toBe('0 B');
    expect(formatUptime(3661)).toBe('1h 01m');
  });
});
