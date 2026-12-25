export const RETRY_PAUSES_MS: readonly number[] = [400, 1200, 3000];

export function pause(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function retried<T>(task: () => Promise<T>, mayRetry: () => boolean = () => true): Promise<T> {
  for (const ms of RETRY_PAUSES_MS) {
    try {
      return await task();
    } catch (error) {
      if (mayRetry()) {
        await pause(ms);
      }
      if (!mayRetry()) {
        throw error;
      }
    }
  }
  return task();
}
