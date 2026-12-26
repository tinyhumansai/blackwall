package main

import "context"

// summary shows what is on chain now, and what it took to get there.
func (w *work) summary(ctx context.Context) error {
	p := w.project
	file, err := w.builds.file()
	if err != nil {
		return err
	}
	if err := mustBeThere(ctx, w.chain, p, file); err != nil {
		return err
	}
	w.say("  program    %s\n  hash       %s\n  source     %s at %s", p.program, codeHash(file), w.source, w.commit)
	if there, err := w.account(ctx, p.config()); err != nil {
		return err
	} else if there == nil {
		w.say("  it isn't initialized")
	} else if _, err := checkState(ctx, w.chain, p); err != nil {
		return err
	}
	w.say("  TINY vault %s\n  RAM vault  %s\n  config     %s\n  interface  %s\n  record     %s",
		p.vault(), p.ramVault(), p.config(), idlAddress(p.program), recordAddress(w.key, p.program))
	lines, err := w.journal.lines()
	if err != nil {
		return err
	}
	w.say("transactions, without the parts of the upload")
	for _, line := range lines {
		w.say("  %s", line)
	}
	if w.cluster == "mainnet" {
		w.say("links")
		for _, key := range []string{p.program.String(), p.ramMint.String(), p.collection().String()} {
			w.say("  https://explorer.solana.com/address/%s\n  https://solscan.io/account/%s", key, key)
		}
		if err := w.remote().verified(ctx, p.program, codeHash(file)); err != nil {
			w.say("  not verified yet: %v", err)
		}
	}
	return nil
}
