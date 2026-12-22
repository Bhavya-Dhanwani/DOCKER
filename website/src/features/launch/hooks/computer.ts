import { useEffect, useState } from 'react';
import { SYSTEMS } from '../content.ts';

/** Which of SYSTEMS a browser runs on, and whether it is a phone or tablet, which can run none of them. */
export function readAgent(ua: string, touches = 0) {
  const ipad = /Macintosh/.test(ua) && touches > 1; // an iPad says it is a Mac
  return {
    system: /Windows/.test(ua) ? 0 : /Mac|iPhone|iPad/.test(ua) ? 1 : 2,
    phone: ipad || /Android|iPhone|iPad|Mobi/.test(ua),
    arm: /aarch64|arm64|armv8/i.test(ua),
  };
}

type Hints = { getHighEntropyValues(k: string[]): Promise<{ architecture?: string }> };

/** The visitor's computer, its command and the right file for its processor. */
export function useComputer() {
  const [agent] = useState(() => readAgent(navigator.userAgent, navigator.maxTouchPoints));
  const it = SYSTEMS[agent.system]!;
  const [file, setFile] = useState(it.files.find((f) => agent.arm && f.cpu === 'arm') ?? it.files[0]!);
  useEffect(() => {
    // only Chrome and Edge say which processor it is; elsewhere the first file is the usual one
    (navigator as { userAgentData?: Hints }).userAgentData
      ?.getHighEntropyValues(['architecture'])
      .then((v) => setFile((was) => it.files.find((f) => f.cpu === v.architecture) ?? was))
      .catch(() => {});
  }, [it]);
  return { ...agent, it, file };
}
