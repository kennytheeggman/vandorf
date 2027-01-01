package app

import (
	"context"
	"fmt"
	"time"

	"example.com/demo/app/types"
)

func OpenJobs(ctx context.Context, room int) (chan int, error) { return make(chan int, room), nil }

func Add(ctx context.Context, jobs chan int, job int) error {
	select {
	case jobs <- job:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

func Close(ctx context.Context, jobs chan int) error {
	close(jobs)
	return nil
}

func Take(ctx context.Context, jobs chan int) (types.Next, error) {
	select {
	case job, ok := <-jobs:
		if !ok {
			return types.Next{Tag: "Empty"}, nil
		}
		return types.Next{Tag: "Job", Job: job}, nil
	case <-ctx.Done():
		return types.Next{}, ctx.Err()
	}
}

// Stands in for real work: takes 50 ms.
func Do(ctx context.Context, job int) error {
	time.Sleep(50 * time.Millisecond)
	return nil
}

func Report(ctx context.Context, done []int, most int) (string, error) {
	return fmt.Sprintf("%d jobs: %d + %d + %d, at most %d at once", done[0]+done[1]+done[2], done[0], done[1], done[2], most), nil
}
