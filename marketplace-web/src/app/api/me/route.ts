import { open } from '@/server/http';
import { authService } from '@/server/modules/auth/auth.service';
import { likeService } from '@/server/modules/likes/like.service';
import type { Me } from '@/shared/types/market';

export const GET = open(async ({ user }): Promise<Me> => ({
  user: user && { login: user.login, avatar: user.avatar, admin: authService.isAdmin(user) },
  likes: user ? await likeService.of(user) : [],
}));
