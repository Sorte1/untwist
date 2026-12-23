import { retried } from './retry';
import type { WorkerReply } from './types';

export interface Warm {
  readonly ready: Promise<Worker>;
  readonly stop: () => void;
}

function awaitReady(worker: Worker, module: Promise<WebAssembly.Module>): Promise<Worker> {
  return new Promise((resolve, reject) => {
    worker.onmessage = (event: MessageEvent<WorkerReply>) => {
      if (event.data.kind === 'ready') {
        resolve(worker);
      } else if (event.data.kind === 'failed') {
        reject(new Error(event.data.message));
      }
    };
    worker.onerror = (event) => reject(new Error(event.message || 'its worker script did not load'));
    module.then((compiled) => worker.postMessage({ kind: 'init', module: compiled }), reject);
  });
}

export function warmWorker(spawn: () => Worker, module: Promise<WebAssembly.Module>): Warm {
  let worker: Worker | null = null;
  let over = false;
  const attempt = async () => {
    const next = spawn();
    worker = next;
    try {
      return await awaitReady(next, module);
    } catch (error) {
      next.terminate();
      throw error;
    }
  };
  module.catch(() => {
    over = true;
  });
  return {
    ready: retried(attempt, () => !over),
    stop: () => {
      over = true;
      worker?.terminate();
    },
  };
}
