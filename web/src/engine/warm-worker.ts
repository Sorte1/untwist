import { retried } from './retry';
import { staysSilent } from './silence';
import type { WorkerReply } from './types';

const NOT_LOADED = 'its worker script did not load';

export interface Warm {
  readonly ready: Promise<Worker>;
  readonly stop: () => void;
}

function awaitReady(worker: Worker, module: Promise<WebAssembly.Module>, isOver: () => boolean, download: () => Promise<unknown>): Promise<Worker> {
  return new Promise((resolve, reject) => {
    let heard = false;
    worker.onmessage = (event: MessageEvent<WorkerReply>) => {
      heard = true;
      if (event.data.kind === 'ready') {
        resolve(worker);
      } else if (event.data.kind === 'failed') {
        reject(new Error(event.data.message));
      }
    };
    worker.onerror = (event) => {
      heard = true;
      reject(new Error(event.message || NOT_LOADED));
    };
    void staysSilent(() => heard || isOver(), download).then((silent) => {
      if (silent) {
        reject(new Error(NOT_LOADED));
      }
    });
    module.then((compiled) => worker.postMessage({ kind: 'init', module: compiled }), reject);
  });
}

export function warmWorker(spawn: () => Worker, module: Promise<WebAssembly.Module>, download: () => Promise<unknown>): Warm {
  let worker: Worker | null = null;
  let over = false;
  const attempt = async () => {
    const next = spawn();
    worker = next;
    try {
      return await awaitReady(next, module, () => over, download);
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
