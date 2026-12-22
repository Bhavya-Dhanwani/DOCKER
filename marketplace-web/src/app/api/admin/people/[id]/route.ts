import { z } from 'zod';
import { adminOnly } from '@/server/http';
import { peopleService } from '@/server/modules/people/people.service';

export const PATCH = adminOnly(async ({ user, params, body }) => peopleService.block(user, params.id!, z.object({ blocked: z.boolean() }).parse(await body()).blocked));
