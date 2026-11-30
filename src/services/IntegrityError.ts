
export class IntegrityError extends Error {
    issues: string[];

    constructor(issues: string[]) {
        super(`Integrity check failed: ${issues.length} issue(s) found`);
        this.name = 'IntegrityError';
        this.issues = issues;
    }
}
