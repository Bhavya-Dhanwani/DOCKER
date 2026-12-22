import { adminOnly } from '@/server/http';
import { peopleService } from '@/server/modules/people/people.service';

export const GET = adminOnly(({ req }) => peopleService.list(req.nextUrl.searchParams.get('q') ?? ''));
