import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

const accounts = [
  {
    name: "Algora",
    description: "Für über Algora vergütete GitHub-Beiträge. Prüfe deine Transaktionen und richte dort das Auszahlungskonto ein.",
    label: "Algora-Transaktionen öffnen",
    url: "https://algora.io/user/transactions",
  },
  {
    name: "PayPal",
    description: "Für Zahlungen, die auf deinem PayPal-Konto eingegangen sind. Wähle in der Wallet „Geld abbuchen“ und dein verknüpftes Bankkonto.",
    label: "PayPal-Wallet öffnen",
    url: "https://www.paypal.com/myaccount/wallet",
  },
  {
    name: "Stripe",
    description: "Für Einnahmen auf deinem eigenen Stripe-Konto. Im Dashboard siehst du verfügbare Auszahlungen, ihren Status und den voraussichtlichen Eingang.",
    label: "Stripe-Auszahlungen öffnen",
    url: "https://dashboard.stripe.com/payouts",
  },
];

export function PayoutPanel() {
  const enabled = useStore(s => s.settings.tool_permissions?.business !== false && s.settings.tool_permissions?.web !== false);
  if (!enabled) return <p className="panel-note">Aktiviere Business und Web &amp; Wetter für die Auszahlungswege.</p>;
  return <div className="research">
    <p className="panel-note">Wähle das Konto, auf dem dein Geld eingegangen ist. Der Anbieter zeigt dir nach der Anmeldung Guthaben und Auszahlungsbedingungen.</p>
    <ul className="list payout-accounts">{accounts.map(account => <li key={account.name}>
      <strong>{account.name}</strong>
      <span>{account.description}</span>
      <PanelLink href={account.url}>{account.label}</PanelLink>
    </li>)}</ul>
  </div>;
}
