import { getBackend } from "../backend";
import { useStore } from "../store";

export function PanelLink({ href, children }: { href: string; children: React.ReactNode }) {
  if (!/^https?:\/\//i.test(href)) return <>{children}</>;
  return <a href={href} title={href} className="panel-link" onClick={event => {
    event.preventDefault();
    void getBackend().then(b => b.openUrl(href)).catch(e => useStore.setState({ error: String(e) }));
  }}>{children}</a>;
}
