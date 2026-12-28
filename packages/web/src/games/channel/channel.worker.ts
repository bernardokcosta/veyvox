import type { VeyvoxGameBridgeClientMessage } from '@veyvox/shared/src/games';
import type { FromWorker, ToWorker } from './messages';
import { ChannelSession, type NoAdmission } from './session';
import { connectDirectly, connectThroughServer, hasWebTransport, type Admission } from './transport';

const page = self as unknown as {
  postMessage(message: FromWorker): void;
  onmessage: ((event: MessageEvent<ToWorker>) => void) | null;
  close(): void;
};

let session: ChannelSession | null = null;
let answer: ((admission: Admission | NoAdmission) => void) | null = null;

function start({ origin, people, port }: Extract<ToWorker, { type: 'start' }>): void {
  const opened = new ChannelSession({
    post: (message, transfer = []) => port.postMessage(message, transfer),
    admit: () => new Promise((resolve) => {
      answer = resolve;
      page.postMessage({ type: 'admit' });
    }),
    onSignal: (from, signal) => page.postMessage({ type: 'signal', from, signal }),
    connectDirectly: hasWebTransport() ? connectDirectly : null,
    connectThroughServer: (admission, events, patienceMs) => connectThroughServer(admission, origin, events, patienceMs),
  });
  opened.setPeople(people);
  session = opened;

  port.onmessage = ({ data }: MessageEvent<VeyvoxGameBridgeClientMessage | null>) => {
    if (data?.type === 'game:realtime_send') {
      opened.send(data);
    } else if (data?.type === 'game:realtime_close') {
      opened.close();
    }
  };
}

page.onmessage = ({ data }) => {
  switch (data.type) {
    case 'start':
      start(data);
      break;
    case 'repeat':
      session?.repeat();
      break;
    case 'admission':
      answer?.(data.admission);
      break;
    case 'people':
      session?.setPeople(data.people);
      break;
    case 'signal':
      session?.signal(data.to, data.signal);
      break;
    case 'close':
      session?.close();
      page.close();
      break;
  }
};
