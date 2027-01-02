export function reactionDelayMs(userChars: number, rand: () => number = Math.random): number {
  // Brief "reading" pause after receiving a message before the typing indicator appears.
  return Math.round(Math.min(1800, 650 + userChars * 45) + rand() * 350);
}

export function typingDurationMs(text: string, rand: () => number = Math.random): number {
  // Stickers are quick to send; text bubbles follow human typing speed (~4 chars/sec) with jitter.
  if (text.startsWith("[[sticker:")) {
    return Math.round(600 + rand() * 500);
  }
  const chars = Array.from(text).length;
  const perChar = 170 + rand() * 70;
  return Math.min(4000, Math.max(450, Math.round(chars * perChar)));
}
