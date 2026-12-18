import { Button } from "@astryxdesign/core/Button";
import { Heading } from "@astryxdesign/core/Heading";
import { HStack } from "@astryxdesign/core/HStack";
import { Link } from "@astryxdesign/core/Link";
import { Text } from "@astryxdesign/core/Text";
import { BlurIn, Reveal, useSpotlight } from "../ui/motion";
import { Alert } from "../ui/Alert";
import { AnimatedGrid } from "../ui/AnimatedGrid";
import { SplitText } from "../ui/SplitText";
import { PixelBlast } from "../ui/PixelBlast";
import GlassSurface from "../ui/GlassSurface";

export const DOCS_URL = "https://docs.ace-base.cc/projects/aidc";
// A slow marquee of the standards the console speaks, between the hero and the bento.
const STANDARDS = ["OAuth 2.0", "OpenID Connect", "PKCE", "Client credentials", "Refresh tokens", "Redirect URIs", "JWKS rotation", "Audit trails"];
const CONTROLS = ["Clients", "Redirect URIs", "Scopes", "Credentials", "Branding"];

type TileProps = { className: string; delay?: number; number: string; kicker: string; title: string; children?: React.ReactNode; text?: string };
function Tile({ className, delay = 0, number, kicker, title, text, children }: TileProps) {
  const spotlight = useSpotlight<HTMLElement>();
  return <Reveal delay={delay} className={`bento-cell ${className}`}>
    <article ref={spotlight.ref} onPointerMove={spotlight.onPointerMove} className="landing-tile spotlight">
      <div className="landing-tile-index"><span>{number} @ {kicker}</span><span aria-hidden="true">↗</span></div>
      <Heading level={3} className="landing-tile-title">{title}</Heading>
      {text && <Text color="secondary" className="landing-tile-copy">{text}</Text>}
      {children}
    </article>
  </Reveal>;
}

export function Landing({ onSignIn, failure = null }: { onSignIn: () => void; failure?: string | null }) {
  return <div className="landing">
    <a
      className="skip-link"
      href="#landing-main"
      onClick={(event) => { event.preventDefault(); const main = document.getElementById("landing-main"); main?.focus({ preventScroll: true }); main?.scrollIntoView({ block: "start" }); }}
    >Skip to content</a>
    <header className="landing-nav-wrap">
      {/* ReactBits Glass Surface: real refraction at the rim, frosted elsewhere. */}
      <GlassSurface
        className="landing-glass"
        width="100%"
        height={60}
        borderRadius={999}
        borderWidth={0.06}
        blur={9}
        brightness={54}
        opacity={0.9}
        displace={1.2}
        backgroundOpacity={0.08}
        saturation={1.5}
        distortionScale={-90}
        redOffset={0}
        greenOffset={8}
        blueOffset={16}
        renderer="auto"
      >
        <nav className="landing-nav" aria-label="Primary">
          <HStack gap={2} vAlign="center" className="landing-brand">
            <img src="/assets/icon.png" alt="" width={28} height={28} />
            <Text weight="semibold">AIDC</Text>
            <span className="landing-brand-description">Ace Identity Developer Console</span>
          </HStack>
          <HStack gap={3} vAlign="center" className="landing-nav-actions">
            <span className="landing-nav-docs"><Link href={DOCS_URL}>Documentation</Link></span>
            <Button label="Sign in" variant="primary" onClick={onSignIn} />
          </HStack>
        </nav>
      </GlassSurface>
    </header>
    <main className="landing-main" id="landing-main" tabIndex={-1}>
      {failure && <div className="landing-failure">
        <Alert color="critical" dismissible ariaTitle="Sign-in failed">{failure}</Alert>
      </div>}
      <section className="landing-hero" aria-labelledby="landing-title">
        <AnimatedGrid className="landing-hero-grid" cell={42} duration={30} fade={90} />
        <PixelBlast className="landing-hero-field" />
        <div className="landing-hero-copy">
          <Reveal><p className="landing-eyebrow"><span className="landing-eyebrow-dot" aria-hidden="true" /> The Ace Base @ Identity tools</p></Reveal>
          <Reveal delay={70}>
            <Heading level={1} type="display-1" id="landing-title" className="landing-hero-title">
              <SplitText text="Identity infrastructure." /><br /><em><SplitText text="Without the noise." delay={420} stagger={34} /></em>
            </Heading>
          </Reveal>
          <BlurIn delay={200}><Text color="secondary" className="landing-lede">One focused workspace for the apps connected to Ace ID. Configure clients, manage credentials, and understand authentication at a glance.</Text></BlurIn>
          <Reveal delay={190}><HStack gap={3} vAlign="center" wrap="wrap" className="landing-actions">
            <Button label="Continue with Ace ID" variant="primary" size="lg" onClick={onSignIn} />
            <Button label="Read the documentation" size="lg" href={DOCS_URL} />
          </HStack></Reveal>
        </div>
      </section>

      <div className="landing-marquee" aria-hidden="true">
        <div className="landing-marquee-track">
          {[0, 1].map((copy) => <div className="landing-marquee-group" key={copy}>
            {STANDARDS.map((standard) => <span key={standard}>{standard}<span className="landing-marquee-sep">/</span></span>)}
          </div>)}
        </div>
      </div>

      <section aria-labelledby="capabilities" className="landing-section">
        <Reveal><Heading level={2} type="display-2" id="capabilities" className="landing-section-title">Everything your app needs. <em>Nothing pretending to be you.</em></Heading></Reveal>
        <div className="landing-bento">
          <Tile className="tile-wide" number="01" kicker="Configure" title="Application control" text="Manage clients, redirect URIs, scopes, credentials, and application settings from one workspace.">
            <ul className="landing-chips" aria-label="What you can configure">{CONTROLS.map((item) => <li key={item}>{item}</li>)}</ul>
          </Tile>
          <Tile className="tile-narrow" delay={90} number="02" kicker="Connect" title="Standards, not shortcuts" text="OAuth 2.0 and OpenID Connect through a clear, focused surface." />
          <Tile className="tile-narrow" delay={60} number="03" kicker="Observe" title="Visibility when it counts" text="Authentication activity and operational signals, right beside the app." />
          <Tile className="tile-wide" delay={120} number="04" kicker="Boundary" title="Ace ID handles identity. AIDC handles your apps." text="That split is deliberate: sign-in, security and passkeys stay with Ace ID." />
          <Reveal delay={90} className="bento-cell tile-full">
            <section className="landing-tile landing-cta" aria-labelledby="landing-cta-title">
              <AnimatedGrid className="landing-cta-grid" cell={34} duration={24} fade={48} />
              <Heading level={2} type="display-2" id="landing-cta-title" className="landing-cta-title"><SplitText text="Ship the app." stagger={22} /><br /><em><SplitText text="Trust the identity layer." delay={240} stagger={22} /></em></Heading>
              <Button label="Enter the console" variant="primary" size="lg" onClick={onSignIn} />
            </section>
          </Reveal>
        </div>
      </section>
    </main>
    <footer className="landing-footer">
      <span>AIDC <span aria-hidden="true">@</span> The Ace Base</span>
      <span>Identity by Ace ID. Application control by AIDC.</span>
      <span>© {new Date().getFullYear()}</span>
    </footer>
  </div>;
}
