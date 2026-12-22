import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { isStill, useTravel } from '../../../../shared/hooks/motion';
import Float from '../../../../shared/ui/jsx/Float';
import { TRY } from '../../content';
import { exec, type Machine } from '../../hooks/shell';
import styles from '../css/Try.module.css';

interface TryProps {
  machine: Machine;
  onMachine: (m: Machine) => void;
}

const SCRIPT = [TRY[0]!, TRY[1]!, TRY[3]!]; // what scrolling types

/**
 * A terminal that runs the real commands on a pretend engine; what is running sits on the whale's back
 * (stage.ts). Scrolling types the first few, until the visitor takes over.
 */
export default function Try({ machine, onMachine }: TryProps) {
  const [log, setLog] = useState<string[]>(['Nothing is running.', 'Start something and watch the whale.']);
  const [line, setLine] = useState('');
  const past = useRef<string[]>([]);
  const at = useRef(0);
  const screen = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLElement>(null);
  const live = useRef(machine); // several commands can run before React draws again
  live.current = machine;
  const typed = useRef(0); // lines of the script done; Infinity once the visitor types

  useEffect(() => void (screen.current!.scrollTop = screen.current!.scrollHeight), [log]);

  const run = (text: string) => {
    if (!text.trim()) return;
    const r = exec(text, live.current);
    past.current.push(text);
    at.current = past.current.length;
    setLog((l) => (r.clear ? r.out : [...l, `$ ${text}`, ...r.out].slice(-200)));
    live.current = r.machine;
    onMachine(r.machine);
    setLine('');
  };
  const mine = () => (typed.current = Infinity);
  useTravel(box, (p) => {
    if (isStill()) return;
    for (;;) {
      const text = SCRIPT[typed.current];
      if (!text) return;
      const x = (p - 0.06 - typed.current * 0.27) / 0.2;
      if (x < 1) return setLine(text.slice(0, Math.max(0, Math.round(x * text.length))));
      typed.current++;
      run(text);
    }
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    run(line);
  };
  const recall = (e: KeyboardEvent) => {
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    at.current = Math.max(0, Math.min(past.current.length, at.current + step));
    setLine(past.current[at.current] ?? '');
  };

  const up = machine.boxes.filter((b) => b.up).length;
  return (
    <section ref={box} id="try" className={styles.track}>
      <div className={styles.try}>
      <div className={styles.words}>
        <h2>
          <Float text="Still docker." />
        </h2>
        <p>Your scripts, Dockerfiles and compose files keep working. Run something: every container is a crate on its back.</p>
        <div className={styles.window} data-solid onClick={() => getSelection()?.isCollapsed && input.current!.focus({ preventScroll: true })}>
          <div ref={screen} className={styles.screen} role="log" aria-label="Terminal output" data-lenis-prevent={log.length > 10 || undefined}>
            {log.map((l, i) => (
              <pre key={i} data-typed={l.startsWith('$ ') || undefined}>
                {l || ' '}
              </pre>
            ))}
          </div>
          <form onSubmit={submit} className={styles.line}>
            <span aria-hidden="true">$</span>
            <input ref={input} value={line} onFocus={mine} onChange={(e) => setLine(e.target.value)} onKeyDown={recall} placeholder="docker help" aria-label="Type a docker command" autoCapitalize="off" autoCorrect="off" autoComplete="off" spellCheck={false} />
          </form>
        </div>
        <ul className={styles.chips}>
          {TRY.map((c) => (
            <li key={c}>
              <button type="button" onClick={() => (mine(), run(c))}>
                {c}
              </button>
            </li>
          ))}
        </ul>
      </div>
      <p className={styles.count}>
        <b>{up}</b> running
        <small>Played in your browser, not on a real engine</small>
      </p>
      </div>
    </section>
  );
}
