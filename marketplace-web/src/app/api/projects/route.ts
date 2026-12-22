import { signedIn } from '@/server/http';
import { projectService } from '@/server/modules/projects/project.service';

export const GET = signedIn(({ user }) => projectService.mine(user));
export const POST = signedIn(async ({ user, body }) => projectService.submit(user, await body()));
