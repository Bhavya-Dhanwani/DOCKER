'use client';
import { useState } from 'react';
import Button from './Button';

/** A button for something that cannot be undone: the first press asks. */
export default function Sure({ text, ask, onSure, disabled }: { text: string; ask: string; onSure: () => void; disabled?: boolean }) {
  const [asking, setAsking] = useState(false);
  if (!asking)
    return (
      <Button look="danger" disabled={disabled} onClick={() => setAsking(true)}>
        {text}
      </Button>
    );
  return (
    <>
      <Button look="danger" disabled={disabled} onClick={onSure} autoFocus>
        {ask}
      </Button>
      <Button onClick={() => setAsking(false)}>Keep it</Button>
    </>
  );
}
