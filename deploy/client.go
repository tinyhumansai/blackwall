package main

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"strconv"
	"sync"
	"time"

	"github.com/gagliardetto/solana-go/rpc"
	"github.com/gagliardetto/solana-go/rpc/jsonrpc"
)

// errRefused is a 401 or 403. Providers block an address that goes on after one, so
// nothing is sent any more in this run.
var errRefused = errors.New("the RPC server refused us (401 or 403): nothing more is sent. " +
	"Check the key and the plan before you try again")

// pace is how gently the RPC server is asked.
type pace struct {
	// gap is the least time between two requests.
	gap time.Duration
	// wait is how long to wait after the first 429. It doubles every time.
	wait time.Duration
	// tries is how often one request is made.
	tries int
}

// maxWait is the longest wait for one 429, also when the server asks for more.
const maxWait = time.Minute

// newClient makes a client that asks slowly, and whose errors never show the address.
func newClient(endpoint string, p pace) (*rpc.Client, secret) {
	s := newSecret(endpoint)
	slow := &slowHTTP{pace: p, client: &http.Client{
		Timeout: time.Minute,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}}
	inner := jsonrpc.NewClientWithOpts(endpoint, &jsonrpc.RPCClientOpts{HTTPClient: slow})
	return rpc.NewWithCustomRPCClient(quietRPC{inner, s}), s
}

// slowHTTP leaves a gap between requests, waits when the server says 429, and stops for
// good when it refuses.
type slowHTTP struct {
	pace    pace
	client  *http.Client
	mu      sync.Mutex
	next    time.Time
	refused bool
}

func (s *slowHTTP) CloseIdleConnections() { s.client.CloseIdleConnections() }

func (s *slowHTTP) Do(r *http.Request) (*http.Response, error) {
	for try := 1; ; try++ {
		if err := s.turn(r.Context()); err != nil {
			return nil, err
		}
		if try > 1 {
			body, err := r.GetBody()
			if err != nil {
				return nil, err
			}
			r.Body = body
		}
		answer, err := s.client.Do(r)
		if err != nil {
			return nil, err
		}
		switch code := answer.StatusCode; {
		case code == http.StatusUnauthorized || code == http.StatusForbidden:
			_ = answer.Body.Close()
			s.mu.Lock()
			s.refused = true
			s.mu.Unlock()
			return nil, errRefused
		case code >= 300 && code < 400:
			_ = answer.Body.Close()
			return nil, fmt.Errorf("the RPC server sent us elsewhere (%d)", code)
		case code != http.StatusTooManyRequests:
			return answer, nil
		}
		_ = answer.Body.Close()
		if try >= s.pace.tries {
			return nil, fmt.Errorf("the RPC server still says 429 after %d tries", try)
		}
		s.hold(answer.Header.Get("Retry-After"), try)
	}
}

// turn waits until the next request may go out.
func (s *slowHTTP) turn(ctx context.Context) error {
	for {
		s.mu.Lock()
		wait := time.Until(s.next)
		refused := s.refused
		if !refused && wait <= 0 {
			s.next = time.Now().Add(s.pace.gap)
		}
		s.mu.Unlock()
		if refused {
			return errRefused
		}
		if wait <= 0 {
			return nil
		}
		if err := sleep(ctx, wait); err != nil {
			return err
		}
	}
}

// hold makes everyone wait after a 429, not only the request that got it.
func (s *slowHTTP) hold(after string, try int) {
	wait := s.pace.wait << (try - 1)
	if seconds, err := strconv.Atoi(after); err == nil {
		wait = max(wait, time.Duration(seconds)*time.Second)
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.next = time.Now().Add(min(wait, maxWait))
}

func sleep(ctx context.Context, d time.Duration) error {
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-time.After(d):
		return nil
	}
}

// quietRPC takes the address out of every error. The library puts it in most of them.
type quietRPC struct {
	inner  jsonrpc.RPCClient
	secret secret
}

func (q quietRPC) CallForInto(ctx context.Context, out any, method string, params []any) error {
	return q.quiet(q.inner.CallForInto(ctx, out, method, params))
}

func (q quietRPC) CallWithCallback(ctx context.Context, method string, params []any, f func(*http.Request, *http.Response) error) error {
	return q.quiet(q.inner.CallWithCallback(ctx, method, params, f))
}

func (q quietRPC) CallBatch(ctx context.Context, requests jsonrpc.RPCRequests) (jsonrpc.RPCResponses, error) {
	answers, err := q.inner.CallBatch(ctx, requests)
	return answers, q.quiet(err)
}

// quiet makes a new error of the text only: the ones inside it also hold the address.
func (q quietRPC) quiet(err error) error {
	switch {
	case err == nil:
		return nil
	case errors.Is(err, errRefused):
		return errRefused
	case errors.Is(err, context.Canceled):
		return context.Canceled
	case errors.Is(err, context.DeadlineExceeded):
		return context.DeadlineExceeded
	}
	return errors.New(q.secret.hide(err.Error()))
}
