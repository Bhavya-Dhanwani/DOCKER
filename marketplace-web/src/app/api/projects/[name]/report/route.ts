import { signedIn } from '@/server/http';
import { reportService } from '@/server/modules/reports/report.service';

export const POST = signedIn(async ({ user, params, body }) => reportService.add(user, params.name!, await body()));
