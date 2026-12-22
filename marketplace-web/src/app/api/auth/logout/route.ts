import { open } from '@/server/http';
import { authService } from '@/server/modules/auth/auth.service';

export const POST = open(() => authService.end());
