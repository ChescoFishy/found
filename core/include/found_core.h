// The C interface to Found's engine (see core/src/ffi.rs).
//
// Paths are UTF-8, absolute, and NUL-terminated. Every function may be called
// from any thread. Pointers returned by fd_*_entries stay valid until the
// listing is freed; strings returned as `char *` are released with
// fd_string_free. Error codes above zero are errno values; the FD_ERROR_*
// codes below are Found's own.

#ifndef FOUND_CORE_H
#define FOUND_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define FD_ERROR_UNKNOWN (-1)
#define FD_ERROR_INTO_ITSELF (-2)
#define FD_ERROR_REPLACES_SOURCE (-3)
#define FD_ERROR_UNSUPPORTED_FILE (-4)
#define FD_ERROR_CHANGED (-5)

typedef struct FdListing FdListing;
typedef struct FdSearch FdSearch;
typedef struct FdJob FdJob;
typedef struct FdFuzzyResults FdFuzzyResults;
typedef struct FdBatchPlan FdBatchPlan;

typedef void (*FdNotifyFn)(void *ctx);

typedef struct {
    const char *path; // NULL for fd_list (all entries share fd_listing_dir); non-NULL for search
    const char *name;
    uint32_t path_len;
    uint32_t name_len;
    int64_t size; // -1 when unknown
    int64_t modified; // milliseconds since 1970
    int64_t created;
    int64_t changed; // inode status change time (ctime), nanoseconds since 1970
    bool is_dir;
    bool is_symlink;
    bool is_hidden;
    bool is_package;
} FdEntry;

enum { FD_SORT_NAME, FD_SORT_MODIFIED, FD_SORT_CREATED, FD_SORT_SIZE, FD_SORT_KIND };

typedef struct {
    uint32_t by; // FD_SORT_*
    bool ascending;
    bool folders_first;
} FdOrder;

// Listing. Returns NULL and sets *error if the folder cannot be read.
FdListing *fd_list(const char *dir, bool show_hidden, FdOrder order, int32_t *error);
const FdEntry *fd_listing_entries(const FdListing *listing, size_t *count);
const char *fd_listing_dir(const FdListing *listing);
void fd_listing_free(FdListing *listing);

// Searching. Freeing a search stops it.
FdSearch *fd_search_start(const char *root, const char *query, bool show_hidden);
void fd_search_set_callback(const FdSearch *search, FdNotifyFn notify, FdNotifyFn release, void *ctx);
bool fd_search_finished(const FdSearch *search);
size_t fd_search_count(const FdSearch *search);
FdListing *fd_search_results(const FdSearch *search, FdOrder order);
void fd_search_free(FdSearch *search);

// Quick changes. They return 0 or an error code.
int32_t fd_rename(const char *from, const char *to);
int32_t fd_create(const char *wanted, bool folder, char **created);

// Jobs run in the background. Freeing a job cancels it.
enum { FD_COPY, FD_MOVE };
enum { FD_KEEP_BOTH, FD_REPLACE, FD_SKIP, FD_MERGE };

typedef struct {
    uint64_t bytes_done;
    uint64_t bytes_total;
    uint64_t items_done;
    uint64_t items_total;
    size_t failures;
    size_t results;
    bool finished;
} FdProgress;

FdJob *fd_transfer(uint32_t action, const char *const *from, const char *const *to, size_t count,
                   uint32_t conflict, const char *copy_suffix);
FdJob *fd_delete(const char *const *paths, size_t count);
FdJob *fd_measure(const char *const *dirs, size_t count);
// The size of a folder that fd_measure has finished with, or -1.
int64_t fd_measured_size(const char *dir);
void fd_job_set_callback(const FdJob *job, FdNotifyFn notify, FdNotifyFn release, void *ctx);
FdProgress fd_job_progress(const FdJob *job);
char *fd_job_current(const FdJob *job);
char *fd_job_failure(const FdJob *job, size_t index, int32_t *code);
char *fd_job_result(const FdJob *job, size_t index, char **from, bool *replaced);
void fd_job_cancel(const FdJob *job);
void fd_job_free(FdJob *job);

void fd_string_free(char *string);

// Fuzzy matching & frecency (command palette).
typedef struct {
    size_t index;
    int32_t score;
    const uint32_t *positions; // UTF-8 byte offsets in the original candidate
    size_t positions_len;
} FdFuzzyMatch;

FdFuzzyResults *fd_fuzzy_rank(const char *query, const char *const *candidates,
                              const int32_t *base_scores, size_t count, size_t max_results);
const FdFuzzyMatch *fd_fuzzy_results_entries(const FdFuzzyResults *results, size_t *count);
void fd_fuzzy_results_free(FdFuzzyResults *results);
int32_t fd_frecency_score(uint32_t visits, int64_t age_seconds);

// Batch rename planning & atomic two-phase execution.
enum { FD_RENAME_REPLACE, FD_RENAME_ADD, FD_RENAME_FORMAT };
enum { FD_RENAME_OK, FD_RENAME_INVALID, FD_RENAME_DUPLICATE, FD_RENAME_EXISTS };

typedef struct {
    uint32_t mode; // FD_RENAME_*
    const char *primary;
    const char *secondary;
    int64_t start_number;
    uint32_t padding;
    bool after_name;
    bool case_sensitive;
} FdBatchRenameOptions;

typedef struct {
    const char *from;
    const char *to;
    const char *new_name;
    bool unchanged;
    uint32_t conflict; // FD_RENAME_OK / INVALID / DUPLICATE / EXISTS
} FdPlannedRename;

FdBatchPlan *fd_batch_rename_plan(const char *const *paths, const bool *is_dirs, size_t count,
                                  FdBatchRenameOptions options);
const FdPlannedRename *fd_batch_plan_entries(const FdBatchPlan *plan, size_t *count);
void fd_batch_plan_free(FdBatchPlan *plan);
int32_t fd_batch_rename_apply(const char *const *from, const char *const *to, size_t count,
                              char **failed_path);

#endif
