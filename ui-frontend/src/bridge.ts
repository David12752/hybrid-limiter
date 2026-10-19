/**
 * Singleton IPC bridge between the React UI and the Rust host.
 *
 * In production (inside the wry WebView) `window.ipc.postMessage` is
 * injected by the WebView runtime. In development (Vite dev server) the
 * bridge silently logs to the console instead.
 */
import type { MeterData, OutMessage, ParamState } from './types';

type MeterHandler = (data: MeterData) => void;
type ParamHandler = (state: ParamState) => void;

class Bridge {
  private meterHandlers: Set<MeterHandler> = new Set();
  private paramHandlers: Set<ParamHandler> = new Set();

  constructor() {
    // The Rust host calls these via evaluate_script:
    //   "window.__bridge.onMeter({...})"
    //   "window.__bridge.onParams({...})"
    (window as unknown as Record<string, unknown>)['__bridge'] = {
      onMeter: (data: MeterData) => {
        this.meterHandlers.forEach(h => h(data));
      },
      onParams: (state: ParamState) => {
        this.paramHandlers.forEach(h => h(state));
      },
    };
  }

  /** Subscribe to meter updates (~60 fps). Returns an unsubscribe fn. */
  onMeter(handler: MeterHandler): () => void {
    this.meterHandlers.add(handler);
    return () => this.meterHandlers.delete(handler);
  }

  /** Subscribe to full parameter sync. Returns an unsubscribe fn. */
  onParams(handler: ParamHandler): () => void {
    this.paramHandlers.add(handler);
    return () => this.paramHandlers.delete(handler);
  }

  /** Notify the host that a drag gesture begins. */
  beginParam(id: string) {
    this.send({ type: 'begin_param', id });
  }

  /** Set a parameter to a normalized [0, 1] value. */
  setParam(id: string, normalized: number) {
    this.send({ type: 'set_param', id, normalized });
  }

  /** Notify the host that a drag gesture ends. */
  endParam(id: string) {
    this.send({ type: 'end_param', id });
  }

  /** Request a resize to one of the three UI scales. */
  resize(scale: number) {
    this.send({ type: 'resize', scale });
  }

  /** Ask the host for the current meter snapshot. */
  requestMeters() {
    this.send({ type: 'req_meters' });
  }

  /** Ask the host for all current parameter values. */
  requestInit() {
    this.send({ type: 'init' });
  }

  private send(msg: OutMessage) {
    const json = JSON.stringify(msg);
    const w = window as unknown as { ipc?: { postMessage(s: string): void } };
    if (w.ipc) {
      w.ipc.postMessage(json);
    } else {
      // Dev-mode fallback: mirror to console so you can open DevTools
      console.debug('[PluginBridge →]', msg);
    }
  }
}

export const bridge = new Bridge();
