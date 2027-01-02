// Runs Python shut in: what a VapourSynth script may do is draw, and little else.
#pragma once

#include <linux/filter.h>
#include <sys/types.h>

#include <string>
#include <vector>

namespace sandbox {

struct Request {
    std::string python;
    // `python -c code`.
    std::string code;
    // The folder of the scripts, which they may read: where it runs.
    std::string folder;
    // Another one it has to read, that Python itself is in; or "".
    std::string home;
    // It gets these as 3 and 4, and nothing else that is open here.
    int talk = -1, pictures = -1;
};

// Starts it, or says why not: where it can't be shut in it is not started. To be
// called on a thread that lives on: with that, it is killed.
pid_t start(const Request& r, std::string& why);

// What it has to put on itself (prctl's PR_SET_SECCOMP) once Python runs and
// before the script does: no other programs from there on.
std::vector<sock_filter> no_programs();

}  // namespace sandbox
