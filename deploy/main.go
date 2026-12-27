// Command deploy puts the program on chain, step by step. README.md says how to use it. Every
// step can be repeated, and nothing is sent without -send and the program's address, typed.
package main

import (
	"bufio"
	"cmp"
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/gagliardetto/solana-go"
)

// steps are in the order of a launch, with those for a program that is live after it.
var steps = []struct {
	name, about string
	// chain is whether the step reads or changes the chain.
	chain bool
	needs []string
	do    func(*work, context.Context) error
}{
	{"ids", "compare the addresses everywhere, or write new ones with -program and -seed", false, nil, (*work).ids},
	{"build", "build the commit twice in Solana's image and test that file", false, nil, (*work).build},
	{"preflight", "check everything that deploy checks, and send nothing", true, []string{"app", "files", "program-key", "lock", "hash"}, (*work).preflight},
	{"deploy", "upload the program, make it, and compare it with the file", true, []string{"app", "files", "program-key", "lock", "hash"}, (*work).deploy},
	{"initialize", "make RAM and the collection, and pause, in one transaction", true, []string{"files", "lock"}, (*work).initialize},
	{"publish", "publish the interface and the record of the build, and have it verified", true, nil, (*work).publish},
	{"open", "check everything again and end the pause", true, []string{"app", "files", "lock"}, (*work).open},
	{"upgrade", "replace the program with the commit's build: upload, make room, upgrade, compare", true, []string{"hash"}, (*work).upgrade},
	{"pause", "stop minting, staking and moves. Every way out stays open", true, nil, (*work).pause},
	{"unpause", "end a pause", true, nil, (*work).unpause},
	{"refund", "close the buffers of uploads that nobody finishes, and get their SOL back", true, nil, (*work).refund},
	{"retire", "report what an old deployment holds, and close it for good if that is nothing", true, []string{"retired"}, (*work).retire},
	{"summary", "show the addresses, transactions, costs and links", true, nil, (*work).summary},
}

// localPoll is the time between two looks at a transaction on this computer.
var localPoll = 200 * time.Millisecond

// work is one run of the command.
type work struct {
	options
	*chain
	project project
	builds  builds
	journal journal
	out     io.Writer
	key     solana.PublicKey
	// changes is the program whose address has to be typed.
	changes solana.PublicKey
	// goesLive is the hash of the file that this run puts on chain, if it does.
	goesLive string
	// replaces is what else has to be typed, if the commit doesn't contain what is live.
	replaces string
}

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	info, err := os.Stdin.Stat()
	person := err == nil && info.Mode()&os.ModeCharDevice != 0
	if err := run(ctx, os.Args[1:], os.Stdin, person, os.Stdout); err != nil {
		if !errors.Is(err, flag.ErrHelp) {
			fmt.Fprintln(os.Stderr, "stopped:", err)
		}
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string, in io.Reader, person bool, out io.Writer) error {
	if len(args) == 0 {
		usage(out)
		return errors.New("name a step")
	}
	for _, step := range steps {
		if step.name != args[0] {
			continue
		}
		o, err := parseOptions(args[1:], out)
		if err != nil {
			return err
		}
		if step.chain {
			step.needs = append([]string{"rpc-file", "key"}, step.needs...)
		}
		if err := o.need(step.needs...); err != nil {
			return err
		}
		w, err := newWork(ctx, o, step.name == "ids", out)
		if err != nil {
			return err
		}
		fmt.Fprintf(out, "%s: program %s, commit %s\n", step.name, w.project.program, w.commit)
		if step.chain {
			return w.onChain(ctx, step.do, in, person)
		}
		return step.do(w, ctx)
	}
	usage(out)
	return fmt.Errorf("there is no step %q", args[0])
}

func usage(out io.Writer) {
	fmt.Fprintln(out, "deploy <step> [flags], in this order. See the flags with: deploy open -h")
	for _, step := range steps {
		fmt.Fprintf(out, "  %-11s %s\n", step.name, step.about)
	}
}

// newWork reads the addresses from the commit, or from what is checked out if they are to be changed.
func newWork(ctx context.Context, o options, checkedOut bool, out io.Writer) (*work, error) {
	var err error
	if o.commit, err = git(ctx, o.repo, "rev-parse", "--verify", cmp.Or(o.commit, "HEAD")+"^{commit}"); err != nil {
		return nil, err
	}
	p, err := committedProject(ctx, o.repo, o.commit)
	if checkedOut {
		p, err = readProject(o.repo)
	}
	if err != nil {
		return nil, err
	}
	b := builds{repo: o.repo, from: o.source, commit: o.commit, out: out}
	return &work{options: o, project: p, builds: b, journal: newJournal(o, p), out: out}, nil
}

// onChain connects to the cluster, does the step, and says what it cost.
func (w *work) onChain(ctx context.Context, do func(*work, context.Context) error, in io.Reader, person bool) (err error) {
	endpoint, err := w.endpoint(person)
	if err != nil {
		return err
	}
	key, err := readKey(w.options.key)
	if err != nil {
		return err
	}
	in = bufio.NewReader(in) // One for all answers: it reads ahead.
	client, hidden := newClient(endpoint, pace{gap: w.gap, wait: 2 * time.Second, tries: 8})
	out := hidden.writer(w.out)
	defer out.(*hiding).Flush()
	w.out, w.builds.out, w.key, w.changes = out, out, key.PublicKey(), w.project.program
	w.chain = &chain{
		rpc: client, key: key, price: w.options.price, sending: w.send, out: out, note: w.journal.note,
		confirm: func() error { return w.ask(in) },
		poll:    2 * time.Second, resend: 10 * time.Second,
	}
	if w.cluster == "localnet" {
		w.poll, w.resend = localPoll, 5*localPoll
	}
	genesis, err := client.GetGenesisHash(ctx)
	if err != nil {
		return err
	}
	if err := w.rightChain(genesis); err != nil {
		return err
	}
	before, err := w.lamports(ctx, w.key)
	if err != nil {
		return err
	}
	err = do(w, ctx)
	if errors.Is(err, errDryRun) {
		w.say("dry run: nothing was sent. Add -send to do it")
		return nil
	}
	if after, left := w.lamports(ctx, w.key); left == nil && w.send && after != before {
		w.say("  this run cost %s, and %s is left", sol(int64(before)-int64(after)), sol(int64(after)))
		err = errors.Join(err, w.journal.cost(int64(before)-int64(after)))
	}
	return err
}

// ask makes a person type what this run changes.
func (w *work) ask(in io.Reader) error {
	if w.goesLive != "" {
		w.say("The program's file has the hash %s", w.goesLive)
	}
	if err := typeAddress(in, w.out, w.cluster, w.changes); err != nil || w.replaces == "" {
		return err
	}
	return typeWord(in, w.out, "This commit doesn't contain what is live. Type the first 8 characters of the hash of what is live", w.replaces)
}

func sol(lamports int64) string {
	return fmt.Sprintf("%.9f SOL", float64(lamports)/float64(solana.LAMPORTS_PER_SOL))
}
