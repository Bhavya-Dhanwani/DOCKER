import Notice from '@/shared/ui/jsx/Notice';
import ProjectTable from './ProjectTable';

export default function Reported() {
  return (
    <ProjectTable
      view="reported"
      q=""
      empty={
        <Notice title="No reports">
          <p>When five people report a project, it goes off the list by itself until you show it again.</p>
        </Notice>
      }
    />
  );
}
