import { createAvatar, createAnimator } from '../avatar.js';
import { disposeTree, FRAME } from './util.js';

export function createProceduralAdapter() {
  const avatar = createAvatar();
  const update = createAnimator(avatar);
  return {
    kind: 'procedural', name: 'Mimi', meta: null,
    root: avatar.root, skeletonRoot: avatar.root, bones: avatar.bones,
    bounds: { hitW: FRAME.hitW, hitH: FRAME.height },
    update,
    dispose() { disposeTree(avatar.root); },
  };
}
