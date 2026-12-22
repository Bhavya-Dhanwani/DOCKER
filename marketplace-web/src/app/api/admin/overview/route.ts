import { adminOnly } from '@/server/http';
import { adminService } from '@/server/modules/projects/admin.service';

export const GET = adminOnly(() => adminService.totals());
export const PATCH = adminOnly(async ({ user, body }) => adminService.setOpen(user, await body()));
