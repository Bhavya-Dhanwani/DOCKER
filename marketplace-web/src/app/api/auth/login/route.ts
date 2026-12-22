import { NextResponse, type NextRequest } from 'next/server';
import { authService } from '@/server/modules/auth/auth.service';

export const GET = async (req: NextRequest) => NextResponse.redirect(await authService.begin(req.nextUrl.searchParams.get('to')));
