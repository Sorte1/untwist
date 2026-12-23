import { pause } from './retry';

export const QUIET_SECONDS = 5;

async function quiet(heard: () => boolean): Promise<boolean> {
  for (let second = 0; second < QUIET_SECONDS && !heard(); second += 1) {
    await pause(1000);
  }
  return !heard();
}

export async function staysSilent(heard: () => boolean, download: () => Promise<unknown>): Promise<boolean> {
  while (await quiet(heard)) {
    const downloaded = await download().then(
      () => true,
      () => false,
    );
    if (downloaded) {
      return quiet(heard);
    }
  }
  return false;
}
