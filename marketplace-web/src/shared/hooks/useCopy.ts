'use client';
import { useEffect, useState } from 'react';

/** Copy a text; `said` tells how it went, for two seconds. */
export function useCopy(text: string) {
  const [said, setSaid] = useState<'' | 'Copied' | 'Select it and copy by hand'>('');
  useEffect(() => {
    if (!said) return;
    const t = setTimeout(() => setSaid(''), 2000);
    return () => clearTimeout(t);
  }, [said]);
  const copy = () => navigator.clipboard.writeText(text).then(() => setSaid('Copied'), () => setSaid('Select it and copy by hand'));
  return { said, copy };
}
