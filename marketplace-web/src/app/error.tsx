'use client';
import Button from '@/shared/ui/jsx/Button';
import Notice from '@/shared/ui/jsx/Notice';

export default function Failed({ reset }: { reset: () => void }) {
  return (
    <Notice title="The marketplace did not answer">
      <p>docker try still works: it brings its own list of apps, and takes any GitHub link.</p>
      <Button onClick={reset}>Try again</Button>
    </Notice>
  );
}
