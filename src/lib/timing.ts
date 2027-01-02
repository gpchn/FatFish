export function reactionDelayMs(userChars: number, rand: () => number = Math.random): number {
  // Brief "reading" pause after receiving a message before the typing indicator appears.
  return Math.round(Math.min(1800, 650 + userChars * 45) + rand() * 350);
}

export function interBubbleGapMs(rand: () => number = Math.random): number {
  // Short pause between two consecutive bubbles before "typing" appears again.
  return Math.round(350 + rand() * 450);
}

export function typingDurationMs(text: string, rand: () => number = Math.random): number {
  // Stickers are quick to send; text bubbles follow human typing speed (~4 chars/sec) with jitter.
  if (text.startsWith("[[sticker:")) {
    return Math.round(700 + rand() * 500);
  }
  const chars = Array.from(text).length;
  // Everyday WeChat rhythm: ~1.5-2.5 Chinese chars per second, with jitter.
  const perChar = 350 + rand() * 150;
  return Math.min(5000, Math.max(700, Math.round(chars * perChar)));
}
