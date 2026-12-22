import { signedIn } from '@/server/http';
import { likeService } from '@/server/modules/likes/like.service';

export const PUT = signedIn(({ user, params }) => likeService.set(user, params.name!, true));
export const DELETE = signedIn(({ user, params }) => likeService.set(user, params.name!, false));
