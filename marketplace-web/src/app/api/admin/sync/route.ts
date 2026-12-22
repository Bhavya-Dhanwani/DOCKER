import { adminOnly } from '@/server/http';
import { adminService } from '@/server/modules/projects/admin.service';

export const POST = adminOnly(({ user }) => adminService.sync(user));
