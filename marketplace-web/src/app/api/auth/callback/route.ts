import { NextResponse, type NextRequest } from 'next/server';
import { config } from '@/server/config';
import { authService } from '@/server/modules/auth/auth.service';

export const GET = async (req: NextRequest) => {
  const q = req.nextUrl.searchParams;
  return NextResponse.redirect(config.site + (await authService.finish(q.get('code'), q.get('state'))));
};
