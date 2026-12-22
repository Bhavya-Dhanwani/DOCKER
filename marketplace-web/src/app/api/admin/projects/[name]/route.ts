import { adminOnly } from '@/server/http';
import { adminService } from '@/server/modules/projects/admin.service';

export const PATCH = adminOnly(async ({ user, params, body }) => adminService.act(user, params.name!, await body()));
export const DELETE = adminOnly(({ user, params }) => adminService.remove(user, params.name!));
