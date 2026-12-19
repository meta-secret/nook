import { SyncStage } from './model'

/** Where a node of the sync journey is. */
export enum NodeState {
  Done = 'done',
  Next = 'next',
  Later = 'later',
}

/** The state of each journey node — this browser, the cloud, other
 * devices — for how far the keyring has travelled. */
export function journeyStates(
  stage: SyncStage,
): readonly [NodeState, NodeState, NodeState] {
  if (stage === SyncStage.LocalOnly)
    return [NodeState.Done, NodeState.Next, NodeState.Later]
  if (stage === SyncStage.Cloud)
    return [NodeState.Done, NodeState.Done, NodeState.Next]
  return [NodeState.Done, NodeState.Done, NodeState.Done]
}
