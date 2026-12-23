import Lenis from 'lenis';
import { useEffect, useRef, useState } from 'react';
import { isStill, travel } from '../../../../shared/hooks/motion';
import { START } from '../../hooks/shell';
import type { Stage } from '../../scene/stage';
import AppTour from './AppTour';
import Bill from './Bill';
import Film from './Film';
import Hero from './Hero';
import Inside from './Inside';
import Init from './Init';
import Install from './Install';
import Loader from './Loader';
import Marketplace from './Marketplace';
import Meter from './Meter';
import Nav from './Nav';
import Scene from './Scene';
import Try from './Try';
import Weight from './Weight';

/** The whole page. The 3D stage lives behind it; sections hand it what they want shown. */
export default function LaunchPage() {
  const stage = useRef<Stage | null>(null);
  const [ready, setReady] = useState(false);
  const [open, setOpen] = useState(isStill);
  const [machine, setMachine] = useState(START);
  const [weight, setWeight] = useState<[number, number]>([0, 0]);

  useEffect(() => {
    if (isStill() || !open) return;
    const lenis = new Lenis({ autoRaf: true, lerp: 0.09, anchors: true });
    lenis.on('scroll', travel);
    return () => lenis.destroy();
  }, [open]);

  useEffect(() => stage.current?.carry(machine.boxes.filter((b) => b.up).length), [machine, ready]);
  useEffect(() => stage.current?.weigh(weight[0] / 100, weight[1] / 100), [weight, ready]);
  useEffect(() => void (open && stage.current?.wear()), [open, ready]);

  return (
    <>
      {!open && <Loader ready={ready} onDone={() => setOpen(true)} />}
      <Nav />
      <Meter />
      <Scene stage={stage} onReady={() => setReady(true)} />
      <main>
        <Hero />
        <Film />
        <Weight onWeigh={setWeight} />
        <Bill />
        <Try machine={machine} onMachine={setMachine} />
        <Init />
        <Marketplace />
        <AppTour />
        <Inside />
        <Install />
      </main>
    </>
  );
}
