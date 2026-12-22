import { adminOnly } from '@/server/http';
import { adminService } from '@/server/modules/projects/admin.service';

export const GET = adminOnly(({ req }) => adminService.list(req.nextUrl.searchParams.get('view') ?? '', req.nextUrl.searchParams.get('q') ?? ''));
