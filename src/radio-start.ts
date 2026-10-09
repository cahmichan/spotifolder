/** Check native cooldowns before touching the player or starting generation. */
export async function beginRadio(actions: {
  check: () => Promise<unknown>;
  activate: () => Promise<unknown>;
  start: () => Promise<unknown>;
}) {
  await actions.check();
  await actions.activate();
  await actions.start();
}
