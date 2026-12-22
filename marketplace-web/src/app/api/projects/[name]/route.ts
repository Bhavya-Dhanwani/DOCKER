import { signedIn } from '@/server/http';
import { projectService } from '@/server/modules/projects/project.service';

export const PUT = signedIn(async ({ user, params, body }) => projectService.update(user, params.name!, await body()));
export const DELETE = signedIn(({ user, params }) => projectService.withdraw(user, params.name!));
