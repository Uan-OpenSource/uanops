import Link from 'next/link';
import { Clock } from './clock';

export default function Home() {
  return (
    <main>
      <h1>Regatta</h1>
      <Clock />
      <Link href="/about">About</Link>
    </main>
  );
}
