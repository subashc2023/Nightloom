// Item 980: the test files that read a component's source as text
// (`*.svelte?raw`, or `readFileSync` of a `.svelte` file) on 2026-11-25,
// when the check in `sourceTextTests980.test.ts` began. 622's reviews found
// these tests break on any refactor that keeps behaviour (the Classic twins'
// split, item 856, had to edit dozens), and the AGENTS.md rule against new
// ones (item 866, 2026-11-19) did not hold: 43 of the 80 test files added
// after it read source text. Nothing new joins this list: a new test calls
// the logic in a `.ts` module and asserts behaviour. A test that is about
// markup itself (an attribute the DOM must carry, a class a stylesheet
// keys on) goes in `MARKUP_TESTS` below with the reason, one line each.
export const BASELINE: readonly string[] = [
  "lib/ContextDial.test.ts",
  "lib/agentRowClick920.test.ts",
  "lib/agentTab591.test.ts",
  "lib/approvalLater743.test.ts",
  "lib/arrivalSample716.test.ts",
  "lib/aside283.test.ts",
  "lib/aside358.test.ts",
  "lib/aside673twin.test.ts",
  "lib/aside685fold.test.ts",
  "lib/aside833.test.ts",
  "lib/aside853parity.test.ts",
  "lib/aside886.test.ts",
  "lib/asideCard657.test.ts",
  "lib/asideLimit674.test.ts",
  "lib/asideMinimize735.test.ts",
  "lib/asideMove734.test.ts",
  "lib/asideParity919.test.ts",
  "lib/asideTab704.test.ts",
  "lib/ask922.test.ts",
  "lib/askBox859.test.ts",
  "lib/askBox884.test.ts",
  "lib/askComment712.test.ts",
  "lib/askJarvis713.test.ts",
  "lib/askLockK.test.ts",
  "lib/askTag753.test.ts",
  "lib/assistantMessage/logic.test.ts",
  "lib/away347.test.ts",
  "lib/bashPassing633.test.ts",
  "lib/bashPassing656.test.ts",
  "lib/bashPassing721.test.ts",
  "lib/bitwardenWords917.test.ts",
  "lib/boxInserts890.test.ts",
  "lib/boxLock.test.ts",
  "lib/boxPlace.test.ts",
  "lib/cache786.test.ts",
  "lib/cache933.test.ts",
  "lib/cache959.test.ts",
  "lib/cacheLook.test.ts",
  "lib/cancelUndo925.test.ts",
  "lib/chatFigures675.test.ts",
  "lib/chatReview796.test.ts",
  "lib/chatReview857.test.ts",
  "lib/claudeBrowser.test.ts",
  "lib/claudeBrowserGate.test.ts",
  "lib/closeKeepsScroll715.test.ts",
  "lib/codeCopy.test.ts",
  "lib/columnDialMotion585.test.ts",
  "lib/composerControls716.test.ts",
  "lib/composerRow618b.test.ts",
  "lib/context559.state.test.ts",
  "lib/copyIcon.test.ts",
  "lib/dialDrive654.test.ts",
  "lib/dialMotion.test.ts",
  "lib/dialPointer586.test.ts",
  "lib/door767.test.ts",
  "lib/dotField.test.ts",
  "lib/draftCost904.test.ts",
  "lib/driveAsk.test.ts",
  "lib/dropLook.test.ts",
  "lib/effortModel666.test.ts",
  "lib/errorWeight700.test.ts",
  "lib/evidence798.test.ts",
  "lib/familyRows.test.ts",
  "lib/fileFollow928.dom.test.ts",
  "lib/foldMotion755.test.ts",
  "lib/handoff705.test.ts",
  "lib/handoff912.state.test.ts",
  "lib/handoff914.test.ts",
  "lib/handoffBubble706.test.ts",
  "lib/handoffMinimize756.test.ts",
  "lib/heldPassage694.test.ts",
  "lib/hint638.test.ts",
  "lib/home763.test.ts",
  "lib/home804.test.ts",
  "lib/homeSources.test.ts",
  "lib/homeStage/brief898.test.ts",
  "lib/homeStage/grow944.test.ts",
  "lib/homeStage/homeMath880.test.ts",
  "lib/homeStage/needs947.test.ts",
  "lib/homeStage/nudge845.test.ts",
  "lib/homeStage/scenarios847.test.ts",
  "lib/homeStage/taskData845.test.ts",
  "lib/homeStage/views845b.test.ts",
  "lib/homeStage/watch873.test.ts",
  "lib/homeStage/watch896.test.ts",
  "lib/htmlPage.test.ts",
  "lib/hudMenu.test.ts",
  "lib/imeKey.test.ts",
  "lib/keep306.test.ts",
  "lib/keepWarm.test.ts",
  "lib/keepers913.test.ts",
  "lib/keptFolds.test.ts",
  "lib/knownWindow714.test.ts",
  "lib/layout628.test.ts",
  "lib/liveContext.test.ts",
  "lib/look629.test.ts",
  "lib/manualHandoff915.test.ts",
  "lib/menus570.test.ts",
  "lib/menus577.test.ts",
  "lib/midturn536.test.ts",
  "lib/midturn720.test.ts",
  "lib/modelFamily.test.ts",
  "lib/modelSeen.test.ts",
  "lib/navigator.test.ts",
  "lib/needsYou753.test.ts",
  "lib/newChatMark615.test.ts",
  "lib/newChatPage563.test.ts",
  "lib/noteDraftStore871.test.ts",
  "lib/notesFilament565.test.ts",
  "lib/passageComments754.test.ts",
  "lib/pasteToCompose.test.ts",
  "lib/pendingBubble465.test.ts",
  "lib/planDials824.test.ts",
  "lib/playwrightLater743.test.ts",
  "lib/projectSwitch.test.ts",
  "lib/queue375drain.test.ts",
  "lib/queuedFlight924.test.ts",
  "lib/queuedFollow560.test.ts",
  "lib/railClose931.test.ts",
  "lib/rasterBacking879.test.ts",
  "lib/recoveredDrafts871.test.ts",
  "lib/redo439.test.ts",
  "lib/removeAsk.test.ts",
  "lib/replyLook617.test.ts",
  "lib/replyMedia.test.ts",
  "lib/replyMotion.test.ts",
  "lib/replyPage.test.ts",
  "lib/replyQuote.test.ts",
  "lib/replyUsage.test.ts",
  "lib/retryLine.test.ts",
  "lib/rightRail/logic.test.ts",
  "lib/rlDemo716.test.ts",
  "lib/row289.test.ts",
  "lib/runGroups556.test.ts",
  "lib/runningHold930.test.ts",
  "lib/schedule527.state.test.ts",
  "lib/schedule531.state.test.ts",
  "lib/schedule535f-clock.state.test.ts",
  "lib/schedule840.state.test.ts",
  "lib/scrimClose927.dom.test.ts",
  "lib/sentComments892.test.ts",
  "lib/sentFileChip.test.ts",
  "lib/sessionCut703.test.ts",
  "lib/settings/searchIndex.test.ts",
  "lib/settings/subscriptionPane.test.ts",
  "lib/settings/wholeCard.test.ts",
  "lib/settingsFilament571.test.ts",
  "lib/shellRun.store.test.ts",
  "lib/sidebar/logic.test.ts",
  "lib/sidebarAsides/logic.test.ts",
  "lib/spawnHeld761.test.ts",
  "lib/state.applyCoalesce.test.ts",
  "lib/stepMotion610.test.ts",
  "lib/stepMotion616.test.ts",
  "lib/stepRamp667.test.ts",
  "lib/stillRunning.test.ts",
  "lib/stopPreview716.test.ts",
  "lib/stripCatch877.test.ts",
  "lib/svgBacking879.test.ts",
  "lib/tabStrip/logic.test.ts",
  "lib/tableCopy814.test.ts",
  "lib/threadSidebar.test.ts",
  "lib/threadView.test.ts",
  "lib/tip.test.ts",
  "lib/titleBar/logic.test.ts",
  "lib/topBar/logic.test.ts",
  "lib/topBarGauge595.test.ts",
  "lib/transcript/logic.test.ts",
  "lib/transcriptFeatures.test.ts",
  "lib/turnCap.test.ts",
  "lib/unsavedCue867.test.ts",
  "lib/userBubble/logic.test.ts",
  "lib/w4review563.test.ts",
  "lib/w4review567.test.ts",
  "lib/waiting523.test.ts",
  "lib/wrapUpMotion926.test.ts",
  "lib/zoomDefault876.test.ts",
  "remote/homeStage845.test.ts",
  "remote/look.test.ts",
  // Added the same night as the check (2026-11-25), before it was merged: 966, 974/977 (+ phone).
  "lib/appCommands966.test.ts",
  "lib/cardKeys.test.ts",
  "lib/transcriptPrefs.test.ts",
  "remote/toolView.test.ts",
  "lib/centre969.test.ts",
  "lib/needsYou968.test.ts",
  // Same night, before the check merged: 975 (question-card files) and 983 (turn-end / Needs-you files).
  "lib/answerFiles975.test.ts",
  "lib/answerFiles983.test.ts",
];

/** Test files added after 2026-11-25 allowed to read `.svelte` source because
 * what they check is the markup itself: path relative to `src/`, and why. */
export const MARKUP_TESTS: Readonly<Record<string, string>> = {
  // Item 1337: the page card's stylesheet is the thing under test — the hover drawn from the card's class (never the
  // pointer's place), the button row's fixed height, the page area out of scroll anchoring; behaviour is tested by mounting.
  "lib/replyPage1337.dom.test.ts": "the reply page's hover, row height and anchoring rules are its stylesheet (item 1337)",
  // Item 1294b: where the L2 card is mounted (the chat's and an aside's transcript, the phone under Jarvis) and the
  // phone's resume card are markup; the card and the bubbles are tested by mounting them.
  "lib/limitCard1294b.dom.test.ts": "where the L2 limit card and the phone's resume card are mounted is markup (item 1294b)",
  // Item 1285: the card's full width (no email-card cap) and that it replaces the moon row in AssistantMessage are
  // markup and CSS; the stations, clock and Stop are tested by mounting BackgroundWait.
  "lib/backgroundWait1285.dom.test.ts": "the card's width CSS and its place in AssistantMessage are markup (item 1285)",
  // Item 1234: where the warm read-out is mounted (the sidebar's foot, above Terminal; no placement switch left) and
  // the list's rows and buttons are markup; the logic is tested by mounting WarmPill and through keepWarm.svelte.
  "lib/keepers/warmPill1234.dom.test.ts": "the read-out's place in Sidebar and KeepersList's rows are markup (item 1234)",
  // Item 1122: the bug was a class collision between scoped and global CSS (.lk) — the check is the class names and rules.
  "lib/keyRow1122.test.ts": "the key row's class and app.css's AskLock rule are markup and CSS (item 1122)",
  // Item 1084: one case checks MidTurnBubble's wiring (the waiting bubble notes on leaving, the delivered one runs landMid unless a Send now flight lands); the logic itself is tested through midBrighten.ts.
  "lib/midBrighten.test.ts": "MidTurnBubble's wiring of noteLeft/landMid is markup (item 1084)",
  // Item 1073: the check is the answer labels and the card's look (gate class, lock tag, rail) — markup and scoped CSS.
  "lib/permissionCard1073.test.ts": "the permission card's answer words and gate look are markup and scoped CSS (item 1073)",
  // Item 1039: the spec's check is the rendered button set itself (Send now / Edit / Cancel, no stop or check icon) in both looks and the aside.
  "lib/midturn1039.test.ts": "the pending bubble's exact button set and icons are markup (item 1039's Check)",
  // Item 993e (review T1): the hold toast's Undo must be App.svelte's real X, so the test asserts the toast loop draws <ToastX>.
  "lib/refAct993e.dom.test.ts": "App.svelte's toast loop must draw ToastX, the X the test clicks (item 993e, review T1)",
  // Item 1008: parses every component as the compiler does (svelte/compiler `parse`), asserting no element's words
  // start or end with a space Svelte 5 drops ("84kcached"); no text is matched, the AST is the subject.
  "lib/svelteSpaces1008.test.ts": "a whitespace lint over every component's parsed markup (item 1008)",
  // Item 1010: happy-dom has no layout, so the footer's no-overlap guarantee can only be asserted on its CSS rules.
  "lib/replyFooter1010.test.ts": "the reply footer's flex-wrap / nowrap rules are the subject; no layout engine in happy-dom (item 1010)",
  // Item 993g: a security call-site rule, not markup: which files may name the command that allows a phone to send.
  "lib/phoneKeyAllowCallers993g.test.ts": "who names phone_key_allow is the subject: one binding, one caller (the Allow button), none in phone- or listener-driven code (item 993g)",
  // Item 1230: eight tests from items 1209-1228 (2026-12-05..08) read component source with no entry here, so this
  // check was red. Each case below that reads source is a wiring or markup guard; the logic in each file is tested
  // by behaviour beside it. (browserRestart1203's source case was logic and moved to claudeBrowser.ts instead.)
  // Item 1209: the code-block wrap is CSS (`pre` rules in four components); happy-dom has no layout to measure it.
  "lib/codeWrap1209.test.ts": "the code-block wrap rules are CSS in four components; no layout engine in happy-dom (item 1209)",
  // Item 1210: which component draws his sent words (UserWords everywhere) and the aside box's padding rule and CSS.
  "lib/aside1210sent.dom.test.ts": "every sent-words renderer goes through UserWords, and the aside box's padding is CSS (item 1210)",
  // Item 1212: the minimized aside line's × — its class, its place outside the line's role=button, its two-line tooltip.
  "lib/asideMiniClose1212.test.ts": "the minimized line's × button, its place and tooltip, are AsideCard markup (item 1212)",
  // Item 1214: Send in an aside is not greyed by the block (the disabled attribute) and the click handler speaks.
  "lib/aside1213stash.dom.test.ts": "Send's disabled attribute and its click wiring in Composer are markup (item 1214)",
  // Item 1203: both chips pass `waiting` to chipShown and the composer hands it in for the chat and the aside.
  "lib/browserWaits1203.dom.test.ts": "the chips' and the composer's `waiting` prop wiring is markup (item 1203)",
  // Item 1218: the aside notice's branch order (a command wait before the stuck words) in AsideTranscript's markup.
  "lib/commandWait1218.test.ts": "the order of AsideTranscript's notice branches is markup (item 1218)",
  // Item 1228: Remote.svelte calls parseAsideStart / askingFromList; the functions themselves are tested beside it.
  "remote/asideAll1228.test.ts": "where the phone page calls the aside start/end readers is wiring (item 1228)",
  // Item 1228: the phone aside draws the chat's own cardBody snippet for every card kind, not a waits-on-the-Mac line.
  "remote/asideCards1228.test.ts": "the phone aside and chat share one cardBody snippet in Remote.svelte, markup (item 1228)",
  // Item 1294c: the card's narrow-width CSS (stack, no ellipsis — layout happy-dom cannot measure; measured in WebKit
  // stills) and where the phone's aside sheet mounts the L2 card.
  // Item 1294d: the phone's card CSS (brackets, stroked icons; layout happy-dom cannot draw — measured in WebKit stills)
  // and the button's one word in the chat's card source.
  "remote/limit1294d.dom.test.ts": "the phone limit card's bracket/icon CSS and its button wording are markup (item 1294d)",
  // Item 1294e: which Mac components the phone mounts and the ns-btn kinds they use, so the phone's copy of app.css's button rules covers them
  // (corners, hover, press, disabled — drawn by WebKit, measured in stills).
  "remote/limit1294e.dom.test.ts": "which Mac components the phone mounts and their ns-btn kinds are markup; the phone's copy of app.css's button rules is CSS (item 1294e)",
  "remote/limit1294c.dom.test.ts": "the L2 card's narrow-width CSS and its mount in the phone's aside sheet are markup (item 1294c)",
  // Item 1357: the place itself is tested by mounting `toastPlace`; the one source read checks App's `.toasts` carries
  // the action and the corner lift is gone.
  "lib/toastSpot1357.dom.test.ts": "App's toast stack carrying use:toastPlace (no corner lift) is wiring markup (item 1357)",
};
