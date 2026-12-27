package main

import (
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gagliardetto/solana-go"
)

// home is the website that the program's constants point at.
const home = "https://blackwall.fund"

// The first block of each public cluster, which tells them apart whatever the RPC address says.
var (
	mainnet = solana.MustHashFromBase58("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d")
	devnet  = solana.MustHashFromBase58("EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG")
	testnet = solana.MustHashFromBase58("4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY")
)

// options are the flags. They are the same for every step.
type options struct {
	cluster                  string
	repo, app, files, source string
	commit, old, lock, site  string
	rpcFile, key, programKey string
	program, seed            string
	hash                     string
	siteDown                 bool
	retired, lose, buffer    string
	price                    uint64
	gap                      time.Duration
	send                     bool
}

func parseOptions(args []string, out io.Writer) (options, error) {
	var o options
	f := flag.NewFlagSet("deploy", flag.ContinueOnError)
	f.SetOutput(out)
	f.StringVar(&o.cluster, "cluster", "mainnet", "mainnet, or localnet for a validator on this computer")
	f.StringVar(&o.repo, "repo", "..", "this repository")
	f.StringVar(&o.app, "app", "", "the application's repository, whose addresses must be the same")
	f.StringVar(&o.files, "files", "", "folder with the files that the site must serve: ram.json, locks.json and their pictures")
	f.StringVar(&o.source, "source", "https://github.com/tinyhumansai/blackwall", "where anyone can get the source")
	f.StringVar(&o.commit, "commit", "", "the commit to deploy; the current one if empty")
	f.StringVar(&o.hash, "hash", "", "for the steps that put a file on chain: the hash that a build on another computer gave. No other file is taken")
	f.BoolVar(&o.siteDown, "site-down", false, "for the upgrade step: go on although the site doesn't answer. Its server must be able to read moves when it is back")
	f.StringVar(&o.old, "old", "", "old addresses that nothing may name any more, separated by commas")
	f.StringVar(&o.lock, "lock", "", `a lock's NFT whose metadata the site serves, or "none" if there is no lock yet`)
	f.StringVar(&o.site, "site", "", "only with localnet: a site on this computer instead of "+home)
	f.StringVar(&o.rpcFile, "rpc-file", "", "file with the RPC address. It is never shown")
	f.StringVar(&o.key, "key", "", "keypair file of the deployer, who can then upgrade the program and change its settings")
	f.StringVar(&o.programKey, "program-key", "", "keypair file of the program's address, for the deploy step")
	f.StringVar(&o.program, "program", "", "for the ids step: the new program address")
	f.StringVar(&o.seed, "seed", "", "for the ids step: the new RAM seed")
	f.StringVar(&o.retired, "retired", "", "for the retire step: the old program")
	f.StringVar(&o.lose, "lose", "", "for the retire step: exactly what is destroyed, as its report says it")
	f.StringVar(&o.buffer, "buffer", "", "for the refund step: one more buffer, by its address")
	f.Uint64Var(&o.price, "price", 20_000, "priority fee, in millionths of a lamport per compute unit")
	f.DurationVar(&o.gap, "gap", 150*time.Millisecond, "least time between two requests to the RPC server")
	f.BoolVar(&o.send, "send", false, "really send, after you type the program's address. Without it nothing is sent")
	if err := f.Parse(args); err != nil {
		return o, err
	}
	if f.NArg() != 0 {
		return o, fmt.Errorf("what is %q? The step comes first, then the flags", f.Arg(0))
	}
	return o, nil
}

// need makes sure that these flags were given.
func (o options) need(names ...string) error {
	given := map[string]string{
		"app": o.app, "files": o.files, "rpc-file": o.rpcFile, "key": o.key, "program-key": o.programKey, "hash": o.hash, "lock": o.lock, "retired": o.retired,
	}
	var missing []string
	for _, name := range names {
		if given[name] == "" {
			missing = append(missing, "-"+name)
		}
	}
	if len(missing) > 0 {
		return fmt.Errorf("this step needs %s", strings.Join(missing, ", "))
	}
	return nil
}

func isNear(host string) bool { ip := net.ParseIP(host); return host == "localhost" || ip.IsLoopback() }

// endpoint reads the RPC address and refuses one that doesn't fit the cluster. Its errors never
// show the address. person is whether someone can type an answer.
func (o options) endpoint(person bool) (string, error) {
	raw, err := readPrivate(o.rpcFile)
	if err != nil {
		return "", err
	}
	address := strings.TrimSpace(string(raw))
	u, err := url.Parse(address)
	if err != nil || u.Host == "" {
		return "", errors.New("there is no web address in the RPC file")
	}
	switch o.cluster {
	case "mainnet":
		if u.Scheme != "https" {
			return "", errors.New("the RPC address must start with https")
		}
		if o.site != "" {
			return "", errors.New("-site is only for localnet")
		}
		if o.send && !person {
			return "", errors.New("sending to mainnet needs a person at a terminal, who types the program's address")
		}
	case "localnet":
		site, err := url.Parse(o.site)
		if !isNear(u.Hostname()) || err != nil || o.site != "" && !isNear(site.Hostname()) {
			return "", errors.New("localnet is only for a validator and a site on this computer")
		}
	default:
		return "", fmt.Errorf("the cluster is mainnet or localnet, not %q", o.cluster)
	}
	return address, nil
}

// rightChain compares the chain's first block with the cluster that was asked for.
func (o options) rightChain(genesis solana.Hash) error {
	public := genesis == mainnet || genesis == devnet || genesis == testnet
	if (o.cluster == "mainnet") != (genesis == mainnet) || o.cluster != "mainnet" && public {
		return fmt.Errorf("this isn't %s: its genesis hash is %s", o.cluster, genesis)
	}
	return nil
}

// web is the client for the site. With -site it goes there instead.
func (o options) web() *http.Client {
	client := &http.Client{Timeout: 30 * time.Second, Transport: fresh}
	if o.site != "" {
		client.Transport = elsewhere{o.site}
	}
	return client
}

// fresh makes a new connection for every question: a balancer picks the server for a connection.
var fresh = &http.Transport{Proxy: http.ProxyFromEnvironment, DisableKeepAlives: true, ForceAttemptHTTP2: true}

// elsewhere sends what is meant for our site to another address.
type elsewhere struct{ to string }

func (e elsewhere) RoundTrip(r *http.Request) (*http.Response, error) {
	to, err := url.Parse(e.to)
	if err != nil {
		return nil, err
	}
	if r.URL.Scheme+"://"+r.URL.Host != home {
		return nil, fmt.Errorf("%s isn't on our site", r.URL)
	}
	r = r.Clone(r.Context())
	r.URL.Scheme, r.URL.Host, r.Host = to.Scheme, to.Host, to.Host
	return fresh.RoundTrip(r)
}
