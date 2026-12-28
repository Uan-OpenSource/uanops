'use client';

// Wrong on purpose: the server and the browser each make their own number, so the browser reports a hydration error.
export function Clock() {
  return <p>Boat number {Math.floor(Math.random() * 1_000_000)}</p>;
}
