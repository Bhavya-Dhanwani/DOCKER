import { NextResponse } from 'next/server';
import { projectService } from '@/server/modules/projects/project.service';

export const dynamic = 'force-dynamic';

/** What `docker try` reads. Kept near its users for a minute, so the database sees one request a minute at most. */
export async function GET() {
  try {
    return NextResponse.json(await projectService.forCommand(), { headers: { 'Cache-Control': 'public, s-maxage=60, stale-while-revalidate=60' } });
  } catch (e) {
    console.error(e);
    return NextResponse.json({ error: 'The list is not available' }, { status: 503 });
  }
}
