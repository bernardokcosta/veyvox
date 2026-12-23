import { useEffect, useRef } from 'react';
import type { NavigationType } from 'react-router-dom';
import { useUIStore } from '../stores/uiStore';
import { isMobileEntry, openScreenOnCurrentEntry } from '../utils/mobileHistory';

/**
 * Shows the chat of the address: when the shell mounts (a link, a reload, a
 * scale change that restores the route below settings) and after a navigation.
 * Going back never opens one.
 */
export function useMobileRouteSync(pathname: string, navigationType: `${NavigationType}`): void {
  const mounted = useRef(false);
  const latestType = useRef(navigationType);
  latestType.current = navigationType;
  useEffect(() => {
    const first = !mounted.current;
    mounted.current = true;
    const match = pathname.match(/^\/channels\/([^/]+)\/([^/]+)$/);
    if (!match) return;
    const params = { spaceId: match[1]!, channelId: match[2]! };
    const { mobileStack: stack, pushMobileScreen } = useUIStore.getState();
    const matchesRoute = (entry: (typeof stack)[number] | undefined) =>
      entry?.screen === 'channel-chat' && entry.params?.spaceId === params.spaceId
      && entry.params?.channelId === params.channelId;
    if (stack.at(-1)?.screen === 'settings-appearance') {
      // InterfaceScaleSection currently hands off only the appearance panel
      // when scale crosses into mobile; extend this if it hands off others.
      // Read the stack on every effect run, including StrictMode replay. The
      // existing settings history entry already has the channel URL beneath it.
      if (!stack.some(matchesRoute)) {
        useUIStore.setState({ mobileStack: [
          ...stack.slice(0, -1), { screen: 'channel-chat', params }, stack.at(-1)!,
        ] });
      }
      return;
    }
    if (matchesRoute(stack.at(-1))) return;
    if (!first && latestType.current === 'POP') return;
    // A navigation inside the app made an entry of its own, and after a reload
    // the entry is a screen's already. An address opened directly needs one more,
    // so that back leads to the list.
    if (first ? isMobileEntry() : latestType.current === 'PUSH') openScreenOnCurrentEntry('channel-chat', params);
    else pushMobileScreen('channel-chat', params);
    // Stack changes alone must not push chat over unrelated screens.
  }, [pathname]);
}
