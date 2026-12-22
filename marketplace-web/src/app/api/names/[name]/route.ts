import { open } from '@/server/http';
import { projectService } from '@/server/modules/projects/project.service';

export const GET = open(async ({ params }) => ({ problem: await projectService.nameProblem(params.name!) }));
