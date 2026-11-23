# Jarvis Money Engine: Marktanalyse und Aufbau

Stand: 23.11.2026. Alle Zahlen unten stammen aus den verlinkten Quellen. Das sind meist Blogs und Anbieterseiten mit unklarer Methode, also **Richtwerte, keine geprüften Daten**. Eigene Einschätzungen sind als **Prognose** gekennzeichnet. Verkaufszahlen der Money Engine gibt es noch keine.

## 1. Drei Geschäftsmodelle im Vergleich

Aus den fünf Möglichkeiten (digitale Produkte, Creator-Service, Webseiten, KI-Automatisierung, digitale Tools) habe ich drei verglichen. Creator-Service und Webseiten sind Dienstleistungen für einzelne Kunden wie die KI-Automatisierung, nur mit weniger Spielraum für Automatisierung. Sie fallen deshalb unter Modell B.

### A. Digitale Produkte (Vorlagen, Checklisten, Tabellen, kleine HTML-Werkzeuge)

- **Nachfrage:** großer Markt auf Etsy und Gumroad; mehrere Quellen nennen Wachstum, aber ohne belegte Zahlen ([Deadline Funnel](https://www.deadlinefunnel.com/blog/etsy-digital-products), [Gen-Z-Blog](https://thefrugal-genz-usa.blogspot.com/2026/04/debunking-etsy-digital-template-myths.html)).
- **Konkurrenz:** sehr hoch in breiten Kategorien, etwa Canva-Vorlagen ([Passive Income Tools](https://passive-income-tools.pages.dev/blog/selling-canva-templates-passive-income-2026)); in engen Nischen geringer.
- **Startkosten:** sehr gering. Gumroad nimmt laut einer Quelle 10 % je Verkauf ([dev.to](https://dev.to/wedgemethoddev/how-to-sell-digital-products-online-a-complete-guide-n5e)); vor Nutzung die aktuelle Preisseite prüfen.
- **Automatisierung:** hoch. James kann Inhalte selbst erstellen und prüfen, die Plattform liefert aus. Das Hochladen und Veröffentlichen braucht eine Freigabe.
- **Laufende Kosten:** gering, im Wesentlichen KI-Kosten und Plattformgebühren.
- **Gewinnpotenzial:** unsicher. Die Angaben reichen von 1.000 bis 5.000 $ im Monat für mittlere Shops bis „Median 1.200 $“ ([MoneyInc](https://moneyinc.com/how-profitable-is-an-etsy-business-selling-digital-products/), [Creator Revenue Calculator](https://creatorrevenuecalculator.com/blog/how-much-do-digital-product-creators-make-2026/)), alles unbelegt. **Prognose:** in den ersten Monaten eher 0 bis wenige Verkäufe.

### B. KI-Automatisierung für kleine Unternehmen (Dienstleistung)

- **Nachfrage:** laut Quellen stark, aber dünn belegt ([Virtual Uncle](https://virtualuncle.com/sell-ai-automation-services-small-business/)).
- **Konkurrenz:** mittel, viele neue Agenturen ([Dupple](https://dupple.com/learn/how-to-start-an-ai-automation-agency)).
- **Startkosten:** gering; n8n selbst gehostet kostenlos, Make ab 9 $ im Monat (Dupple).
- **Automatisierung:** gering. Kundengespräche, Angebote, Verträge und Haftung brauchen einen Menschen, bei Verträgen einen zuständigen Erwachsenen.
- **Laufende Kosten:** gering.
- **Gewinnpotenzial:** hoch je Kunde. Genannt werden 500 bis 1.500 $ im Monat für kleine Betriebe ([Taskip](https://taskip.net/ai-automation-agency-pricing/)) und 60 bis 150 $ pro Stunde auf Upwork (Virtual Uncle).

### C. Digitale Tools (Micro-SaaS)

- **Nachfrage:** stark abhängig von der Nische.
- **Konkurrenz:** mittel.
- **Startkosten:** mittel: Hosting, Domain, Zahlungsanbieter.
- **Automatisierung:** mittel. Code schreibt James, aber Betrieb, Support und Updates laufen dauerhaft weiter.
- **Laufende Kosten:** mittel.
- **Gewinnpotenzial:** niedrig im Normalfall. Genannt wird ein Median um 145 $ Monatsumsatz, wobei viele Produkte nicht wachsen ([Big Ideas DB](https://bigideasdb.com/state-of-indie-saas-revenue-2026), [Mean CEO](https://blog.mean.ceo/?p=11213)).

## 2. Bewertung

Die Skala geht von 1 (schlecht) bis 5 (gut). Bei Konkurrenz und Kosten heißt 5: wenig Konkurrenz beziehungsweise geringe Kosten. Weil das System möglichst selbstständig laufen soll, zählt Automatisierung doppelt und das Gewinnpotenzial 1,5-fach.

| Kriterium (Gewicht) | A Digitale Produkte | B KI-Automatisierung | C Digitale Tools |
| --- | --- | --- | --- |
| Nachfrage (1) | 4 | 4 | 3 |
| Konkurrenz (1) | 1 | 3 | 3 |
| Startkosten (1) | 5 | 4 | 3 |
| Automatisierung (2) | 4 | 2 | 3 |
| Laufende Kosten (1) | 4 | 4 | 3 |
| Gewinnpotenzial (1,5) | 2 | 4 | 2 |
| **Summe** | **25** | **25** | **21** |

## 3. Entscheidung: A, digitale Produkte in engen Nischen

A und B liegen gleichauf. Den Ausschlag geben die Vorgaben des Projekts:

1. **Autonomie:** Bei A erstellt, prüft und beschreibt James das Produkt selbst; ein Mensch gibt nur die Veröffentlichung frei. Bei B hängt jeder Euro an Gesprächen, Angeboten und Verträgen.
2. **Recht und Haftung:** A braucht keine Kundenverträge über Projektleistungen. Verkauf und Konten gibt trotzdem ein zuständiger Erwachsener frei. Regelmäßiges Verkaufen ist eine gewerbliche Tätigkeit; Gewerbe und Steuern vorher klären lassen.
3. **Gegen die Konkurrenz:** keine breiten Kategorien, sondern deutschsprachige Nischen mit klarer Zielgruppe, und nur Formate, die James vollständig selbst erzeugt (Markdown, CSV- und Tabellen-Vorlagen, druckbare HTML-Checklisten, kleine HTML-Werkzeuge).
4. **B bleibt Plan zwei:** Gibt es echte Verkäufe und Erfahrung, kann die Engine später Automatisierungs-Angebote vorbereiten, mit Freigabe für jeden Vertrag.

## 4. Aufbau in James

| Modul | Aufgabe | Freigabe |
| --- | --- | --- |
| Opportunity Scanner (MarketResearchAgent) | sucht mit Websuche Nischen-Ideen | nein |
| Market Research (MarketResearchAgent) | prüft Nachfrage und Konkurrenz mit Quellen, bewertet 1–5, verwirft schwache Ideen | nein |
| Product Creator (ProductDevelopmentAgent) | erstellt die Produktdateien im Ordner `Money Engine` und prüft sie selbst | nein |
| Marketing (MarketingAgent) | schreibt Produkttext, Stichwörter und einen **Preisvorschlag** | – |
| Sales Manager (SalesAgent) | legt eine Freigabe „Veröffentlichen“ an; nach dem Ja lädt der Mensch hoch und trägt Verkäufe ein | **ja** |
| Customer Support (CustomerSupportAgent) | entwirft Antworten auf Kundenfragen; Senden durch den Menschen | **ja** |
| Revenue Tracker (FinanceAgent) | trennt echte Einnahmen und Ausgaben von geschätzten KI-Kosten | Zahlungen: **immer Mensch** |
| BusinessOrchestrator | plant den nächsten Schritt, fängt Fehler ab, schreibt Protokoll und Berichte, lernt aus verkauften und unverkauften Produkten | – |

Alles liegt in der SQLite-Datenbank von James. Das Dashboard „Money Engine“ zeigt die Pipeline, offene Freigaben, Produkte, echte Zahlen, das Protokoll und den letzten Bericht. James veröffentlicht, bezahlt und unterschreibt nie selbst.
