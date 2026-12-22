import { adminOnly } from '@/server/http';
import { logService } from '@/server/modules/log/log.service';

export const GET = adminOnly(() => logService.last());
