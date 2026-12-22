import { ButtonLink } from '@/shared/ui/jsx/Button';
import Notice from '@/shared/ui/jsx/Notice';

export default function NotFound() {
  return (
    <Notice title="There is nothing here">
      <p>The project may have been renamed or taken off the list.</p>
      <ButtonLink href="/">See all projects</ButtonLink>
    </Notice>
  );
}
